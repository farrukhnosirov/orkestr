/**
 * 2.1 phone features over the in-memory adapters: hardware-backed keys
 * (Keystore step-up + device key, legacy migration), notification actions and
 * background push, on-device speech input.
 */
import { p256 } from "@noble/curves/nist.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { b64uDecode, b64uEncode, deviceSigner, encryptNativePush, nobleCrypto, setRemoteCrypto } from "@orkestr/client";
import type { Event } from "@orkestr/protocol";

import { approval, fakeClient, stepUpRequired } from "../test/fakeClient";
import {
  BiometricDeniedError,
  KeyInvalidatedError,
  MemoryBiometricGate,
  MemoryNotifier,
  MemoryPlatformKeys,
  MemoryRecorder,
  MemorySecureKV,
  MemorySpeechInput,
} from "./adapters";
import { createMemoryCore } from "./app";
import { callWithStepUp, resolveWithStepUp } from "./approvals";
import { StepUpKeys, generateDeviceKey, keyStorageFor } from "./keys";
import {
  APPROVAL_CATEGORY,
  APPROVAL_STEPUP_CATEGORY,
  handleBackgroundPush,
  handleNotificationAction,
  notificationCategories,
  pushDataOf,
} from "./notificationActions";
import { registerStepUpKey } from "./pairing";
import { ENGLISH_NOTIFICATION_TEXT, PushManager, routeForNotification } from "./push";
import { VoiceInput, onDeviceSpeechEnabled, setOnDeviceSpeech, speechLocale } from "./voice/input";

beforeAll(() => setRemoteCrypto(nobleCrypto()));

const text = ENGLISH_NOTIFICATION_TEXT;
const utf8 = (s: string) => new TextEncoder().encode(s);

/** What the core verifies for an `orkestr-native-v1` assertion (DER, high-S allowed). */
function verifiesLikeCore(a: { authenticatorData: string; clientDataJSON: string; signature: string }, pub: Uint8Array): boolean {
  const msg = new Uint8Array([...b64uDecode(a.authenticatorData), ...sha256(b64uDecode(a.clientDataJSON))]);
  return p256.verify(b64uDecode(a.signature), msg, pub, { format: "der", lowS: false });
}

describe("hardware step-up key (Android Keystore)", () => {
  it("is generated in Keystore, never in the software gate, and signs only behind the biometric", async () => {
    const kv = new MemorySecureKV();
    const gate = new MemoryBiometricGate();
    const hw = new MemoryPlatformKeys();
    const keys = new StepUpKeys(kv, gate, "android-keystore-wrapped", hw);
    const reg = await keys.create("core-1");
    expect(reg).toMatchObject({ type: "orkestr-native-v1", keyStorage: "android-keystore" });
    expect(gate.data.size).toBe(0); // no software secret
    const meta = await keys.meta("core-1");
    expect(meta).toMatchObject({ storage: "native", securityLevel: "tee", counter: 0 });
    expect(hw.keys.get(meta?.alias as string)?.biometric).toBe(true);

    for (const counter of [1, 2, 3]) {
      const a = await keys.assert("core-1", "dev-1", `ch-${counter}`, "Orkestr");
      expect(verifiesLikeCore(a, b64uDecode(reg.publicKey))).toBe(true);
      expect(Array.from(b64uDecode(a.authenticatorData).slice(33))).toEqual([0, 0, 0, counter]);
    }
    expect(hw.prompts).toBe(3);
    expect(gate.prompts).toBe(0);
  });

  it("maps the Keystore security level to keyStorage", () => {
    expect(keyStorageFor("strongbox")).toBe("android-strongbox");
    expect(keyStorageFor("tee")).toBe("android-keystore");
    expect(keyStorageFor("unknown")).toBe("android-keystore");
    expect(keyStorageFor("software")).toBe("android-keystore-software");
  });

  it("biometric denied / invalidated key → typed errors, nothing sent", async () => {
    const hw = new MemoryPlatformKeys();
    const keys = new StepUpKeys(new MemorySecureKV(), new MemoryBiometricGate(), "software", hw);
    await keys.create("c");
    const client = fakeClient({
      "approvals.resolve": () => {
        throw stepUpRequired();
      },
    });
    hw.allow = false;
    await expect(resolveWithStepUp(client, { approvalId: "a-1", decision: "Approve" }, (c) => keys.assert("c", "d", c, "x"))).rejects.toBeInstanceOf(BiometricDeniedError);
    expect(client.call).toHaveBeenCalledTimes(1);
    hw.allow = true;
    hw.invalidate((await keys.meta("c"))?.alias as string);
    await expect(keys.assert("c", "d", "x", "p")).rejects.toBeInstanceOf(KeyInvalidatedError);
  });

  it("without a biometric enrolled no key is created", async () => {
    const gate = new MemoryBiometricGate();
    gate.enrolled = false;
    const hw = new MemoryPlatformKeys();
    await expect(new StepUpKeys(new MemorySecureKV(), gate, "software", hw).create("c")).rejects.toBeInstanceOf(BiometricDeniedError);
    expect(hw.keys.size).toBe(0);
  });

  it("falls back to the software key when the build has no Keystore module", async () => {
    const hw = new MemoryPlatformKeys();
    hw.supported = false;
    const gate = new MemoryBiometricGate();
    const keys = new StepUpKeys(new MemorySecureKV(), gate, "android-keystore-wrapped", hw);
    expect((await keys.create("c")).keyStorage).toBe("android-keystore-wrapped");
    expect((await keys.meta("c"))?.storage).toBeUndefined();
    expect([...gate.data.keys()]).toEqual(["stepup.c.key"]);
  });

  it("an older core that rejects the hardware keyStorage gets the wrapped label", async () => {
    const hw = new MemoryPlatformKeys();
    hw.securityLevel = "strongbox";
    const keys = new StepUpKeys(new MemorySecureKV(), new MemoryBiometricGate(), "software", hw);
    const client = fakeClient({
      "devices.registerStepUp": (p: Record<string, unknown>) => {
        const ks = (p.credential as { keyStorage: string }).keyStorage;
        if (ks !== "android-keystore-wrapped") throw Object.assign(new Error("native credential: keyStorage must be one of …"), { code: "bad_request" });
        return {};
      },
    });
    await registerStepUpKey(client as never, "c", keys);
    expect(client.calls.map((c) => (c.params.credential as { keyStorage: string }).keyStorage)).toEqual(["android-strongbox", "android-keystore-wrapped"]);
    expect((await keys.meta("c"))?.storage).toBe("native");
  });
});

describe("legacy step-up key migration", () => {
  async function legacyCore() {
    const hw = new MemoryPlatformKeys();
    const core = createMemoryCore({ platformKeys: hw });
    // A 2.0 install: software step-up key in the biometric gate.
    const legacy = await new StepUpKeys(core.o.kv, core.o.gate, "android-keystore-wrapped").create("core-1");
    await core.store.put({ id: "core-1", coreId: "core-1", deviceId: "dev-1", gatewayUrl: "g", corePubKey: "k", deviceName: "n", pairedAt: 1 });
    return { core, hw, legacy };
  }

  it("the old key keeps working; after a successful step-up it is replaced by a hardware key", async () => {
    const { core, hw, legacy } = await legacyCore();
    const registered: Record<string, unknown>[] = [];
    let current = legacy.publicKey;
    const client = fakeClient({
      "approvals.resolve": (p: Record<string, unknown>) => {
        if (!p.stepUp) throw stepUpRequired("ch-1");
        expect(verifiesLikeCore(p.stepUp as never, b64uDecode(current))).toBe(true);
        return { approval: approval({ status: "Approved" }) };
      },
      "devices.registerStepUp": (p: Record<string, unknown>) => {
        registered.push(p.credential as Record<string, unknown>);
        current = (p.credential as { publicKey: string }).publicKey;
        return {};
      },
    });
    expect(await core.stepUpKeys.canUpgrade("core-1")).toBe(true);
    const a = await resolveWithStepUp(client as never, { approvalId: "a-1", decision: "Approve" }, core.stepUp("core-1"));
    expect(a.status).toBe("Approved");
    expect(core.o.gate.prompts).toBe(1); // signed with the legacy key
    await new Promise((r) => setTimeout(r, 0));
    expect(registered).toEqual([expect.objectContaining({ type: "orkestr-native-v1", keyStorage: "android-keystore" })]);
    expect(await core.stepUpKeys.meta("core-1")).toMatchObject({ storage: "native", counter: 0 });
    expect(core.o.gate.data.size).toBe(0); // software secret deleted
    expect(core.upgrades.get("core-1")).toBe("upgraded");

    // Next step-up uses the hardware key.
    await resolveWithStepUp(client as never, { approvalId: "a-1", decision: "Approve" }, core.stepUp("core-1"));
    expect(hw.prompts).toBe(1);
    expect(core.o.gate.prompts).toBe(1);
  });

  it("a failed re-registration keeps the old key and drops the new one", async () => {
    const { core, hw, legacy } = await legacyCore();
    const client = fakeClient({
      "devices.registerStepUp": () => {
        throw Object.assign(new Error("offline"), { code: "disconnected" });
      },
    });
    expect(await core.upgradeStepUp("core-1", client as never)).toBe(false);
    expect(await core.stepUpKeys.meta("core-1")).toMatchObject({ publicKey: legacy.publicKey });
    expect(hw.keys.size).toBe(0);
    expect(core.o.gate.data.size).toBe(1);
    expect(core.upgrades.get("core-1")).toBe("failed");
  });

  it("calls without a step-up do not trigger the upgrade", async () => {
    const { core } = await legacyCore();
    const client = fakeClient({ "devices.revoke": {} });
    await callWithStepUp(client as never, "devices.revoke", { deviceId: "d" }, core.stepUp("core-1"));
    await new Promise((r) => setTimeout(r, 0));
    expect(client.calls.map((c) => c.method)).toEqual(["devices.revoke"]);
  });
});

describe("hardware device key (E2E handshake)", () => {
  it("is generated without user authentication and signs P1363 through the record", async () => {
    const hw = new MemoryPlatformKeys();
    const core = createMemoryCore({ platformKeys: hw });
    const key = await generateDeviceKey(hw, "p-1");
    expect(key.rawKey).toBeUndefined();
    expect(key.nativeKey?.alias).toBe("orkestr.dk.p-1");
    expect(hw.keys.get("orkestr.dk.p-1")?.biometric).toBe(false);
    const rec = { id: "c", coreId: "c", deviceId: "d", gatewayUrl: "g", corePubKey: "k", deviceName: "n", pairedAt: 1, nativeKey: key.nativeKey };
    await core.store.put(rec);
    const stored = await core.store.get("c");
    expect(stored?.nativeKey).toEqual(key.nativeKey);
    const signer = await deviceSigner(stored as never);
    const sig = await signer.sign(utf8("handshake transcript") as Uint8Array<ArrayBuffer>);
    expect(sig).toHaveLength(64);
    expect(p256.verify(sig, utf8("handshake transcript"), b64uDecode(key.nativeKey?.publicKey as string), { lowS: false })).toBe(true);
    expect(hw.prompts).toBe(0);
    expect(hw.silentSigns).toBe(1);
    // unpair deletes the Keystore key
    await core.unpair("c");
    expect(hw.keys.has("orkestr.dk.p-1")).toBe(false);
  });

  it("falls back to a raw key when Keystore is not available", async () => {
    const hw = new MemoryPlatformKeys();
    hw.supported = false;
    const key = await generateDeviceKey(hw, "p-2");
    expect(key.nativeKey).toBeUndefined();
    expect(key.rawKey?.d).toBeTruthy();
    expect((await generateDeviceKey(null, "p-3")).rawKey).toBeTruthy();
  });
});

describe("notification actions", () => {
  const core = () => {
    const c = createMemoryCore();
    jest.spyOn(c, "restore").mockResolvedValue(null);
    return c;
  };
  const data = (stepUp: boolean) => ({ kind: "approval", coreId: "core-1", approvalId: "a-1", stepUp: stepUp ? "1" : "0" });

  it("no separate 'task blocked' notification while a task waits for an approval", async () => {
    const pm = new PushManager(new MemorySecureKV(), new MemoryNotifier());
    const waiting = (reason: string) => ({ kind: "TaskStatusChanged", payload: { taskId: "t", from: "Running", to: "Waiting", reason } }) as unknown as Event;
    expect(await pm.onEvent("c", waiting("awaiting_approval"))).toBeNull();
    expect((await pm.onEvent("c", waiting("needs input")))?.data.kind).toBe("taskBlocked");
  });

  it("defines background Approve/Reject and an in-app Approve for step-up approvals", () => {
    const cats = notificationCategories({ approve: "Approve", approveInApp: "Approve…", reject: "Reject" });
    expect(cats.find((c) => c.id === APPROVAL_CATEGORY)?.actions.map((a) => [a.identifier, a.opensAppToForeground])).toEqual([
      ["approve", false],
      ["reject", false],
    ]);
    expect(cats.find((c) => c.id === APPROVAL_STEPUP_CATEGORY)?.actions.map((a) => [a.identifier, a.opensAppToForeground])).toEqual([
      ["approve", true],
      ["reject", false],
    ]);
  });

  it("live approval notifications carry the category that matches the step-up rule", async () => {
    const pm = new PushManager(new MemorySecureKV(), new MemoryNotifier());
    const ev = (a: ReturnType<typeof approval>) => ({ kind: "ApprovalRequested", payload: { approval: a } }) as unknown as Event;
    expect((await pm.onEvent("c", ev(approval())))?.categoryId).toBe(APPROVAL_STEPUP_CATEGORY);
    const safe = await pm.onEvent("c", ev(approval({ id: "a-2", risk: "Low", danger: null })));
    expect(safe).toMatchObject({ categoryId: APPROVAL_CATEGORY, body: "Action needed", data: { stepUp: "0", approvalId: "a-2" } });
    await pm.setPrefs({ categories: ["approval"], lockScreen: "detailed" });
    expect((await pm.onEvent("c", ev(approval({ id: "a-3", risk: "Medium", danger: null, actionSummary: "npm install" }))))?.body).toBe("npm install");
  });

  it("Approve on a safe request resolves it in the background and replaces the notification", async () => {
    const c = core();
    const client = fakeClient({ "approvals.resolve": { approval: approval({ status: "Approved", risk: "Low" }) } });
    jest.spyOn(c.connections, "get").mockResolvedValue(client as never);
    const r = await handleNotificationAction(c, { actionId: "approve", notificationId: "approval-a-1", data: data(false) }, text);
    expect(r).toEqual({ status: "resolved", decision: "Approve", approvalStatus: "Approved" });
    expect(client.calls).toEqual([{ method: "approvals.resolve", params: { approvalId: "a-1", decision: "Approve" } }]);
    expect(c.o.notifier.dismissed).toEqual(["approval-a-1"]);
    expect(c.o.notifier.shown.at(-1)).toMatchObject({ id: "approval-a-1", body: "Approved" });
    // The same press seen twice (task + in-app listener) is handled once.
    expect(await handleNotificationAction(c, { actionId: "approve", notificationId: "approval-a-1", data: data(false) }, text)).toMatchObject({ status: "ignored" });
    expect(client.calls).toHaveLength(1);
  });

  it("Approve on a step-up approval never resolves in the background; Reject does", async () => {
    const c = core();
    const client = fakeClient({ "approvals.resolve": { approval: approval({ status: "Rejected" }) } });
    jest.spyOn(c.connections, "get").mockResolvedValue(client as never);
    expect(await handleNotificationAction(c, { actionId: "approve", notificationId: "n-2", data: data(true) }, text)).toEqual({ status: "open_app", coreId: "core-1", approvalId: "a-1" });
    expect(client.calls).toHaveLength(0);
    expect(await handleNotificationAction(c, { actionId: "reject", notificationId: "n-2", data: data(true) }, text)).toMatchObject({ status: "resolved", decision: "Reject" });
    expect(client.calls[0]?.params).toEqual({ approvalId: "a-1", decision: "Reject" });
    expect(routeForNotification(data(true), undefined, "approve")).toEqual({ screen: "ApprovalDetail", coreId: "core-1", approvalId: "a-1", autoApprove: true });
  });

  it("a core that still asks for a step-up turns the notification into 'open the app'", async () => {
    const c = core();
    const client = fakeClient({
      "approvals.resolve": () => {
        throw stepUpRequired();
      },
    });
    jest.spyOn(c.connections, "get").mockResolvedValue(client as never);
    expect(await handleNotificationAction(c, { actionId: "approve", notificationId: "n-3", data: data(false) }, text)).toMatchObject({ status: "open_app" });
    expect(c.o.notifier.shown.at(-1)).toMatchObject({ id: "n-3", categoryId: APPROVAL_STEPUP_CATEGORY, data: { stepUp: "1" } });
  });

  it("a failed call can be retried", async () => {
    const c = core();
    const get = jest.spyOn(c.connections, "get").mockRejectedValueOnce(Object.assign(new Error("x"), { code: "unavailable" }));
    expect(await handleNotificationAction(c, { actionId: "reject", notificationId: "n-4", data: data(false) }, text)).toEqual({ status: "failed", error: "unavailable" });
    get.mockResolvedValue(fakeClient({ "approvals.resolve": { approval: approval({ status: "Rejected" }) } }) as never);
    expect(await handleNotificationAction(c, { actionId: "reject", notificationId: "n-4", data: data(false) }, text)).toMatchObject({ status: "resolved" });
  });
});

describe("background push", () => {
  async function twoCores() {
    const c = createMemoryCore();
    c.o.notifier.token = { transport: "fcm", token: "tok" };
    const client = fakeClient({ "push.registerNative": { id: "r", deliverable: true } });
    for (const id of ["core-a", "core-b"]) {
      await c.store.put({ id, coreId: id, deviceId: "d", gatewayUrl: "g", corePubKey: "k", deviceName: "n", pairedAt: 1 });
      await c.push.registerNative(client as never, id);
    }
    return c;
  }
  const payload = { v: 1, eventId: "e-1", category: "approval", ts: "now", title: "Approval needed", body: "Medium-risk Shell action is waiting for you", approvalId: "a-9", detail: "npm install left-pad", stepUp: false };

  it("finds the sending core by its key and shows the real text with actions when detailed", async () => {
    const c = await twoCores();
    await c.push.setPrefs({ categories: ["approval"], lockScreen: "detailed" });
    const sealed = await encryptNativePush((await c.push.payloadKey("core-b")) as Uint8Array<ArrayBuffer>, payload);
    // FCM data as expo-notifications hands it to the task: { data: { k, p: "<json>" } }
    const n = await handleBackgroundPush(c, { data: { k: "approval", p: JSON.stringify(sealed) } }, text);
    expect(n).toEqual({
      id: "approval-a-9",
      title: "Orkestr",
      body: "npm install left-pad",
      data: { kind: "approval", coreId: "core-b", approvalId: "a-9", stepUp: "0" },
      categoryId: APPROVAL_CATEGORY,
    });
  });

  it("generic lock screen keeps the generic text; unknown keys show nothing", async () => {
    const c = await twoCores();
    const sealed = await encryptNativePush((await c.push.payloadKey("core-a")) as Uint8Array<ArrayBuffer>, { ...payload, stepUp: true });
    const n = await handleBackgroundPush(c, { data: { dataString: JSON.stringify({ k: "approval", p: JSON.stringify(sealed) }) } }, text);
    expect(n).toMatchObject({ body: "Action needed", categoryId: APPROVAL_STEPUP_CATEGORY, data: { coreId: "core-a", stepUp: "1" } });
    const foreign = await encryptNativePush(new Uint8Array(32).fill(7), payload);
    expect(await handleBackgroundPush(c, { data: { k: "approval", p: JSON.stringify(foreign) } }, text)).toBeNull();
    expect(pushDataOf({ data: { other: 1 } })).toBeNull();
  });

  it("older cores without approvalId/stepUp: task text only, never a background Approve", async () => {
    const c = await twoCores();
    await c.push.setPrefs({ categories: ["approval", "taskCompleted"], lockScreen: "detailed" });
    const key = (await c.push.payloadKey("core-a")) as Uint8Array<ArrayBuffer>;
    const done = await encryptNativePush(key, { v: 1, eventId: "e-2", category: "taskCompleted", ts: "now", title: "Task completed", body: "all green" });
    expect(await handleBackgroundPush(c, { data: { p: JSON.stringify(done), k: "taskCompleted" } }, text)).toMatchObject({ body: "Task completed: all green", data: { kind: "taskCompleted", coreId: "core-a" } });
    const old = await encryptNativePush(key, { ...payload, stepUp: undefined } as never);
    expect((await handleBackgroundPush(c, { data: { p: JSON.stringify(old), k: "approval" } }, text))?.categoryId).toBe(APPROVAL_STEPUP_CATEGORY);
  });
});

describe("on-device speech input", () => {
  const client = () => fakeClient({ "voice.transcribe": { text: "from the computer" } });

  it("uses the phone's recognizer when enabled and available", async () => {
    const kv = new MemorySecureKV();
    const speech = new MemorySpeechInput();
    speech.next = { text: " stop all agents ", onDevice: true };
    const rec = new MemoryRecorder();
    const v = new VoiceInput({ kv, speech, recorder: rec });
    expect(await v.path()).toBe("core"); // off by default
    await setOnDeviceSpeech(kv, true);
    expect(await onDeviceSpeechEnabled(kv)).toBe(true);
    expect(await v.start("ru")).toBe("device");
    expect(speech.starts).toEqual([{ language: "ru-RU", preferOffline: true }]);
    expect(rec.recording).toBe(false);
    const c = client();
    expect(await v.stop(c as never, "ru")).toEqual({ text: "stop all agents", via: "device", onDevice: true });
    expect(c.calls).toHaveLength(0); // no audio sent
  });

  it("falls back to recording + voice.transcribe when the recognizer is missing or fails", async () => {
    const kv = new MemorySecureKV();
    await setOnDeviceSpeech(kv, true);
    const speech = new MemorySpeechInput();
    speech.available = false;
    const rec = new MemoryRecorder({ base64: "AAAA", mimeType: "audio/mp4" });
    const v = new VoiceInput({ kv, speech, recorder: rec });
    expect(await v.start("en")).toBe("core");
    const c = client();
    expect(await v.stop(c as never, "en")).toEqual({ text: "from the computer", via: "core", onDevice: false });
    expect(c.calls[0]).toEqual({ method: "voice.transcribe", params: { audioBase64: "AAAA", mimeType: "audio/mp4", language: "en" } });

    const flaky = new MemorySpeechInput();
    jest.spyOn(flaky, "start").mockRejectedValue(Object.assign(new Error("busy"), { code: "speech_unavailable" }));
    expect(await new VoiceInput({ kv, speech: flaky, recorder: new MemoryRecorder() }).start("en")).toBe("core");
    expect(await new VoiceInput({ kv, speech: null, recorder: new MemoryRecorder() }).path()).toBe("core");
    expect(speechLocale("en")).toBe("en-US");
  });
});
