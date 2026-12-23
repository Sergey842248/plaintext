// The history of generated passwords and usernames (DESIGN "Generated values"), for the extension's background, its
// full view and the web app: one sealed copy per account, `generated:<key>`, beside its vaults' copies. Only the core
// reads it; this keeps what the core gives back.

/** `get`, `set` and `del`: this browser's storage. `open()`: the unlocked accounts' `[key, Generated]`, the first of
 *  which keeps what's used next, and `close` what to do with that list after. `keys()`: every account's key here, locked ones' too. */
export function generatedHistory({ get, set, del, open, keys, close = () => {} }) {
  const at = (key) => `generated:${key}`
  // One at a time across this origin's pages and the background, which all write the same copies.
  const turn = (f) => navigator.locks.request('plaintext-generated', f)
  const opened = (f) =>
    turn(async () => {
      const all = await open()
      try {
        return await f(all)
      } finally {
        close(all)
      }
    })
  return {
    /** A value the generator made was used: copied, filled or put in an item's editor. One that can't be kept (no room
     *  left) fails nothing: what the person did is done. */
    record: ({ value, username = false, site = '' }) =>
      opened(async ([first]) => {
        if (!first) return
        const sealed = first[1].add((await get(at(first[0]))) ?? undefined, String(value ?? ''), Boolean(username), String(site ?? ''))
        if (sealed) await set(at(first[0]), sealed)
      }).catch(() => {}),
    /** `[{at, value, username, site}]`, latest first. What's too old goes from the storage too. */
    list: () =>
      opened(async (all) => {
        const out = []
        for (const [key, g] of all) {
          const kept = await get(at(key))
          if (!kept) continue
          const { list, sealed } = JSON.parse(g.list(kept))
          if (sealed) await set(at(key), sealed)
          else if (sealed === '') await del(at(key))
          out.push(...list)
        }
        return out.sort((a, b) => b.at - a.at)
      }),
    clear: () =>
      turn(async () => {
        for (const key of await keys()) await del(at(key))
      }),
    /** The account `key` is gone from here, so its values go: after one being recorded, which would bring them back. */
    forget: (key) => turn(() => del(at(key))),
  }
}
