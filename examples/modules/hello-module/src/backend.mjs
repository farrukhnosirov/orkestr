// Backend of the Hello module: a Node.js process started by Orkestr with
// ORKESTR_MODULE_URL / ORKESTR_MODULE_TOKEN / ORKESTR_MODULE_ID set.
// It may be stopped at any time; Orkestr restarts it after a crash.
import { connectModuleBackend } from "@orkestr/module-sdk/backend";

const mod = await connectModuleBackend();
let greetings = 0;

// The status bar item declared in the manifest (`contributes.statusBar`, id "hello")
// shows the greeting count; the app updates it at once.
const showCount = () =>
  mod
    .setStatusItem("hello", {
      text: { en: `Hello ×${greetings}`, ru: `Привет ×${greetings}` },
      tooltip: { en: `${greetings} greeting(s) so far`, ru: `Приветствий: ${greetings}` },
    })
    .catch(() => {});

// Called from the panel: `ork.invoke("greet", { name })`.
mod.handle("greet", (params) => {
  greetings += 1;
  void showCount();
  const name = typeof params?.name === "string" && params.name.trim() ? params.name.trim().slice(0, 80) : "world";
  return { text: `Hello, ${name}!`, greetings };
});

// The "Hello: greet" command (palette, voice) has no panel, so it comes here.
mod.handle("command:greet", async () => {
  greetings += 1;
  void showCount();
  await mod.log("info", `greeting #${greetings} from a command`);
  return null;
});

// Uses the module token: only `projects.list` is granted by the manifest.
mod.handle("stats", async () => {
  const { projects } = await mod.client.call("projects.list", {});
  return { projects: projects.length, greetings };
});

const stop = () => {
  mod.close();
  process.exit(0);
};
process.on("SIGTERM", stop);
process.on("SIGINT", stop);
