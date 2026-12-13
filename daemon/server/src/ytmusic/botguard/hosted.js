// BotGuard client and minter, after bgutils-js (MIT), for a page in a real browser.
globalThis.kopuzRunBotguard = async (interpreter, program, globalName) => {
  new Function(interpreter)();
  const vm = globalThis[globalName];
  if (!vm || typeof vm.a !== "function") throw new Error("BotGuard VM not found");
  const functions = {};
  const callback = (asyncSnapshot, shutdown, passEvent, checkCamera) => {
    Object.assign(functions, { asyncSnapshot, shutdown, passEvent, checkCamera });
  };
  await vm.a(program, callback, true, undefined, () => {}, [[], []])[0];
  for (let i = 0; i < 10000 && !functions.asyncSnapshot; i++) {
    await new Promise((resolve) => setTimeout(resolve, 1));
  }
  if (!functions.asyncSnapshot) throw new Error("BotGuard gave no snapshot function");
  globalThis.kopuzSignalOutput = [];
  return await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("BotGuard snapshot timed out")), 30000);
    functions.asyncSnapshot((answer) => {
      clearTimeout(timer);
      resolve(answer);
    }, [undefined, undefined, globalThis.kopuzSignalOutput, undefined]);
  });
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
