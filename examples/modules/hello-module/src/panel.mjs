// UI of the Hello module: runs in a sandboxed iframe and talks to Orkestr
// only through the bridge (`@orkestr/module-sdk/ui`).
import { connectModuleUi } from "@orkestr/module-sdk/ui";

const TEXT = {
  en: {
    title: "Hello from a module",
    projects: "Your projects",
    none: "No projects yet.",
    greet: "Greet",
    name: "Your name",
    events: "Task status changes seen: {n}",
    backendDown: "The backend did not answer: {error}",
    settings: "Nothing to configure yet — this page shows how a settings section is contributed.",
  },
  ru: {
    title: "Привет от модуля",
    projects: "Ваши проекты",
    none: "Проектов пока нет.",
    greet: "Поприветствовать",
    name: "Ваше имя",
    events: "Изменений статуса задач: {n}",
    backendDown: "Бэкенд не ответил: {error}",
    settings: "Настраивать пока нечего — эта страница показывает, как модуль добавляет раздел настроек.",
  },
};

const $ = (id) => document.getElementById(id);

async function main() {
  const ork = await connectModuleUi();
  const tr = (key, vars = {}) => {
    const dict = TEXT[ork.locale.split("-")[0]] ?? TEXT.en;
    return (dict[key] ?? TEXT.en[key]).replace(/\{(\w+)\}/g, (_, k) => String(vars[k] ?? ""));
  };
  let seen = 0;

  const renderStatic = () => {
    for (const el of document.querySelectorAll("[data-t]")) el.textContent = tr(el.dataset.t);
    const input = $("name");
    if (input) input.placeholder = tr("name");
    const counter = $("events");
    if (counter) counter.textContent = tr("events", { n: seen });
  };

  const renderProjects = async () => {
    const list = $("projects");
    if (!list) return;
    try {
      const { projects } = await ork.call("projects.list", {});
      list.replaceChildren(
        ...(projects.length === 0
          ? [Object.assign(document.createElement("li"), { textContent: tr("none") })]
          : projects.map((p) => Object.assign(document.createElement("li"), { textContent: p.name }))),
      );
    } catch (e) {
      list.replaceChildren(Object.assign(document.createElement("li"), { textContent: String(e.message ?? e) }));
    }
  };

  renderStatic();
  ork.onLocaleChange(() => renderStatic());
  if (ork.view.kind === "settings") return;

  await renderProjects();
  await ork.subscribe(["TaskStatusChanged"], () => {
    seen += 1;
    renderStatic();
  });

  $("greet")?.addEventListener("click", async () => {
    const out = $("greeting");
    try {
      const reply = await ork.invoke("greet", { name: $("name")?.value ?? "" });
      out.textContent = reply.text;
      await ork.notify(reply.text).catch(() => {});
    } catch (e) {
      out.textContent = tr("backendDown", { error: e.message ?? String(e) });
    }
  });
}

main().catch((e) => {
  document.body.textContent = String(e?.message ?? e);
});
