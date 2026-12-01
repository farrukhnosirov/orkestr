/**
 * External module host UI (Orkestr 2.0, stage 4): the sandboxed iframe for
 * module pages, the postMessage bridge and the contribution mappers the app
 * registries use (panels, commands, settings, status bar, voice, menus).
 */
export { ModuleFrame, type ModuleFrameProps } from "./ModuleFrame";
export {
  CALL_METHOD,
  createModuleBridge,
  INVOKE_METHOD,
  type ModuleBridge,
  type ModuleBridgeClient,
  type ModuleBridgeOptions,
  type ModuleNotification,
} from "./bridge";
export * from "./contributions";
export { currentTheme, entryOf, MODULE_SANDBOX, MODULE_SCHEME, moduleFrameUrl } from "./frame";
export { classifyModuleMethod } from "./policy";
