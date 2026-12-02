/**
 * Native biometric step-up credential (ADR-0038): a WebAuthn-shaped assertion
 * made with a biometric-gated device key and verified by the core with
 * `rpId = NATIVE_STEPUP_RP_ID` and origin `nativeStepUpOrigin(deviceId)`.
 */
import { b64uEncode, be32, concat, utf8 } from "./bytes";
import { type Bytes, type DeviceSigner, remoteCrypto } from "./crypto";
import type { StepUp } from "./webauthn";

export const NATIVE_STEPUP_RP_ID = "orkestr-native-stepup";
export const nativeStepUpOrigin = (deviceId: string) => `orkestr-native:${deviceId}`;

/** `credential` sent to `devices.registerStepUp` for a native key. */
export interface NativeStepUpRegistration {
  type: "orkestr-native-v1";
  credentialId: string;
  /** Raw SEC1 P-256 public key, base64url. */
  publicKey: string;
  /**
   * Where the private key lives: `android-strongbox` / `android-keystore` /
   * `android-keystore-software` = generated inside Android Keystore
   * (StrongBox / TEE / software-only Keystore), non-exportable,
   * every signature behind a biometric prompt (Orkestr 2.1+ cores);
   * `*-wrapped` = a software key encrypted by Keystore/Keychain.
   */
  keyStorage: NativeKeyStorage;
}

export type NativeKeyStorage =
  | "android-strongbox"
  | "android-keystore"
  | "android-keystore-software"
  | "android-keystore-wrapped"
  | "ios-keychain-wrapped"
  | "software";

/** A signer that produces DER ECDSA signatures itself (Android Keystore `SHA256withECDSA`). */
export interface DerSigner {
  readonly publicKey: Bytes;
  signDer(data: Bytes): Promise<Bytes>;
}

const isDerSigner = (s: DeviceSigner | DerSigner): s is DerSigner => typeof (s as DerSigner).signDer === "function";

/** `credential` for `devices.registerStepUp` from a (biometric-gated) step-up key. */
export function nativeStepUpRegistration(
  signer: { readonly publicKey: Uint8Array },
  keyStorage: NativeStepUpRegistration["keyStorage"],
  credentialId: string = b64uEncode(remoteCrypto().randomBytes(16)),
): NativeStepUpRegistration {
  return { type: "orkestr-native-v1", credentialId, publicKey: b64uEncode(signer.publicKey), keyStorage };
}

/** DER length prefix (short or one/two-byte long form). */
function derLen(n: number): number[] {
  return n < 0x80 ? [n] : n < 0x100 ? [0x81, n] : [0x82, n >> 8, n & 0xff];
}

/** Minimal DER INTEGER for an unsigned big-endian value. */
function derInt(v: Uint8Array): number[] {
  let i = 0;
  while (i < v.length - 1 && v[i] === 0) i++;
  const body = [...v.subarray(i)];
  if ((body[0] as number) & 0x80) body.unshift(0);
  return [0x02, ...derLen(body.length), ...body];
}

/** Reads one DER length at `i`; returns [length, next index]. */
function readDerLen(der: Uint8Array, i: number): [number, number] {
  const b = der[i];
  if (b === undefined) throw new Error("derToP1363: truncated");
  if (b < 0x80) return [b, i + 1];
  const n = b & 0x7f;
  if (n < 1 || n > 2 || i + 1 + n > der.length) throw new Error("derToP1363: bad length");
  let len = 0;
  for (let k = 0; k < n; k++) len = (len << 8) | (der[i + 1 + k] as number);
  return [len, i + 1 + n];
}

/** DER `SEQUENCE { INTEGER r, INTEGER s }` → P1363 `r‖s` (`size` bytes each; 32 for P-256). */
export function derToP1363(der: Uint8Array, size = 32): Bytes {
  if (der[0] !== 0x30) throw new Error("derToP1363: not a DER sequence");
  let [seqLen, i] = readDerLen(der, 1);
  if (i + seqLen !== der.length) throw new Error("derToP1363: trailing bytes");
  const out = new Uint8Array(size * 2);
  for (let part = 0; part < 2; part++) {
    if (der[i] !== 0x02) throw new Error("derToP1363: expected INTEGER");
    const [len, start] = readDerLen(der, i + 1);
    let v = der.subarray(start, start + len);
    if (v.length !== len || len === 0) throw new Error("derToP1363: truncated INTEGER");
    while (v.length > 1 && v[0] === 0) v = v.subarray(1);
    if (v.length > size) throw new Error("derToP1363: INTEGER too large");
    out.set(v, part * size + size - v.length);
    i = start + len;
  }
  if (i !== der.length) throw new Error("derToP1363: trailing bytes");
  return out;
}

/** P1363 `r‖s` → DER `SEQUENCE { INTEGER r, INTEGER s }` (WebAuthn signature encoding). */
export function p1363ToDer(sig: Uint8Array): Bytes {
  if (sig.length === 0 || sig.length % 2 !== 0) throw new Error("p1363ToDer: bad signature length");
  const h = sig.length / 2;
  const body = [...derInt(sig.subarray(0, h)), ...derInt(sig.subarray(h))];
  return new Uint8Array([0x30, ...derLen(body.length), ...body]);
}

/** WebAuthn flags: UP (0x01) | UV (0x04). */
const FLAGS_UP_UV = 0x05;

/**
 * Builds a WebAuthn-shaped assertion with the native step-up key:
 * `authenticatorData = SHA-256(rpId) ‖ flags(UP|UV) ‖ counter_be32`,
 * `clientDataJSON = {"type":"webauthn.get","challenge","origin":"orkestr-native:<deviceId>","crossOrigin":false}`,
 * `signature = DER(ECDSA-SHA256(authenticatorData ‖ SHA-256(clientDataJSON)))`.
 * The caller gates `signer` behind biometrics and persists an increasing `counter`.
 * A `DerSigner` (Android Keystore) returns DER itself; its signature is sent as is.
 */
export async function nativeStepUpAssertion(o: {
  challenge: string;
  deviceId: string;
  credentialId: string;
  counter: number;
  signer: DeviceSigner | DerSigner;
}): Promise<StepUp> {
  if (!Number.isInteger(o.counter) || o.counter < 0 || o.counter > 0xffffffff) {
    throw new Error("nativeStepUpAssertion: counter must be a u32");
  }
  const c = remoteCrypto();
  const authData = concat(await c.sha256(utf8(NATIVE_STEPUP_RP_ID)), new Uint8Array([FLAGS_UP_UV]), be32(o.counter));
  const clientData = utf8(
    JSON.stringify({
      type: "webauthn.get",
      challenge: o.challenge,
      origin: nativeStepUpOrigin(o.deviceId),
      crossOrigin: false,
    }),
  );
  const msg = concat(authData, await c.sha256(clientData));
  const signature = isDerSigner(o.signer) ? await o.signer.signDer(msg) : p1363ToDer(await o.signer.sign(msg));
  return {
    credentialId: o.credentialId,
    authenticatorData: b64uEncode(authData),
    clientDataJSON: b64uEncode(clientData),
    signature: b64uEncode(signature),
  };
}
