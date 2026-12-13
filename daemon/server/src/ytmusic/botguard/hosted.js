// BotGuard client and minter, after bgutils-js (MIT), for a page in a real browser.
const kopuzWithin = (promise, ms, what) =>
  Promise.race([
    promise,
    new Promise((_, reject) => setTimeout(() => reject(new Error(what + " timed out")), ms)),
  ]);

globalThis.kopuzRunBotguard = async (interpreter, program, globalName) => {
  new Function(interpreter)();
  const vm = globalThis[globalName];
  if (!vm || typeof vm.a !== "function") throw new Error("BotGuard VM not found");
  let ready;
  const snapshotReady = new Promise((resolve) => (ready = resolve));
  // BotGuard hands its functions over asynchronously, after `a` returns.
  const callback = (asyncSnapshot) => ready(asyncSnapshot);
  await vm.a(program, callback, true, undefined, () => {}, [[], []])[0];
  const asyncSnapshot = await kopuzWithin(snapshotReady, 5000, "BotGuard's snapshot function");
  globalThis.kopuzSignalOutput = [];
  return await kopuzWithin(
    new Promise((resolve) =>
      asyncSnapshot(resolve, [undefined, undefined, globalThis.kopuzSignalOutput, undefined])
    ),
    5000,
    "BotGuard's snapshot",
  );
};

globalThis.kopuzNewMinter = async (integrityToken) => {
  const getMinter = (globalThis.kopuzSignalOutput || [])[0];
  if (!getMinter) throw new Error("PMD:Undefined");
  const websafe = { "-": "+", "_": "/", ".": "=" };
  const plain = atob(integrityToken.replace(/[-_.]/g, (c) => websafe[c]));
  const minter = await getMinter(Uint8Array.from(plain, (c) => c.charCodeAt(0)));
  if (!(minter instanceof Function)) throw new Error("APF:Failed");
  globalThis.kopuzMinter = minter;
};

globalThis.kopuzMint = async (identifier) => {
  if (!globalThis.kopuzMinter) throw new Error("no minter");
  const pot = await globalThis.kopuzMinter(new TextEncoder().encode(identifier));
  if (!(pot instanceof Uint8Array) || pot.length === 0) throw new Error("ODM:Invalid");
  let binary = "";
  for (const byte of pot) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_");
};
