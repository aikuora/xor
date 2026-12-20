// A project refers to each declaration by object, and the manifest names it: two different
// declarations with one name would make one name mean two things, so they are refused.

/** Adds `declared` by its name, once, refusing another declaration with the same name. */
export function once<T extends { readonly name: string }>(
  found: Map<string, T>,
  what: string,
  declared: T,
): void {
  const known = found.get(declared.name);
  if (known !== undefined && known !== declared) {
    throw `two ${what} are named ${declared.name}`;
  }
  found.set(declared.name, declared);
}
