/*
 * Stands in for Shiki's WebAssembly regex engine, which the diff library names but never starts: every
 * highlighter here uses the JavaScript engine. The app window's content security policy blocks
 * WebAssembly, so an app maps the engine's modules to this one (`turbopack.resolveAlias`).
 */
function unavailable(): never {
  throw new Error("The app window does not allow WebAssembly. Use the JavaScript regex engine.");
}

export { unavailable as createOnigurumaEngine, unavailable as default, unavailable as getWasmInstance, unavailable as loadWasm };
