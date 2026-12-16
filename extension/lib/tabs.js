// Filling a tab, for both backgrounds: background.js (Chrome and Firefox, the
// vaults in WebAssembly) and safari.js (the Plaintext app's vaults).

export function fail(name, message) {
  const e = new Error(message)
  e.name = name
  return e
}

/** The tab's address as the browser reports it, when it's a web page. */
export async function tabPage(tabId) {
  const tab = await chrome.tabs.get(tabId)
  return /^https?:/.test(tab.url ?? '') ? tab.url : null
}

// ---------- A login waiting to be saved ----------

// A sign-up may wait on an emailed code before the person gets to the popup.
const PENDING_FOR_MS = 15 * 60_000

// The offer shows as a badge on the toolbar button and is confirmed in the
// popup: nothing in the page, so a page can't learn what's saved from it or
// trick a click on it.
export async function badge(tabId, on) {
  await chrome.action.setBadgeBackgroundColor({ color: '#1f7a4d', tabId }).catch(() => {})
  await chrome.action.setBadgeText({ text: on ? '1' : '', tabId }).catch(() => {})
}

/** The login waiting to be saved on this tab: `{ key, offer, shown, page, username, password, at }`. */
export async function pending(tabId) {
  const k = `pending:${tabId}`
  const p = (await chrome.storage.session.get(k))[k]
  if (p && Date.now() - p.at <= PENDING_FOR_MS) return p
  if (p) await chrome.storage.session.remove(k)
  return null
}

/** Drop the tab's offer (a newer submit replaces it, even when there's nothing to save). */
export async function dropPending(tabId) {
  await chrome.storage.session.remove(`pending:${tabId}`)
  await badge(tabId, false)
}

/** Offer to save a login submitted on `page`, or a password the generator filled there. `offer(username, password)`
 *  gives `{ key, offer, shown }`, or null when it's saved already or could be nothing. `typed`: the password is
 *  the person's own, typed or pasted into the page (or filled by Plaintext); only such a password may update a saved
 *  login, so a page can't put one of its own choosing in place of the person's (`updates` checks it again where the
 *  offer is made later). */
export async function offerSave(tabId, page, username, password, offer, typed) {
  await dropPending(tabId)
  username = String(username ?? '').slice(0, 512)
  password = String(password ?? '')
  if (!password || password.length > 4096) return null
  const pick = await offer(username, password)
  if (!pick || !updates(pick, typed)) return null
  await chrome.storage.session.set({ [`pending:${tabId}`]: { ...pick, page, username, password, typed: typed === true, at: Date.now() } })
  await badge(tabId, true)
  return null
}

/** Whether an offer may stand: anything but an update, or an update of a password the person made. */
export const updates = (pick, typed) => pick.offer !== 'update' || typed === true

/** Refusing a save offered as new, when a login for it was saved since and the password isn't one the person made. */
export const stale = () => fail('refused', "A login for this was saved since, so Plaintext won't put this password in its place. If it's your new password, update the login yourself.")

/** The waiting login as the popup shows it: never the password, only its first and last characters and its length,
 *  so the person can tell it's the one they just typed (a short one, its length alone). */
export function shownPending(p) {
  const pw = [...p.password]
  const hint = pw.length >= 8 ? `${pw[0]}${'•'.repeat(6)}${pw.at(-1)}, ${pw.length} characters` : `${pw.length} characters`
  return { offer: p.offer, username: p.shown ?? p.username, host: hostOf(p.page), vault: p.vault ?? null, hint }
}

export function hostOf(url) {
  try {
    return new URL(url).host
  } catch {
    return null
  }
}

const CONTENT = ['lib/fields.js', 'content.js']

/** Ask the content script in the tab's top frame. */
export async function fillTab(tabId, request) {
  const ask = () => chrome.tabs.sendMessage(tabId, request, { frameId: 0 })
  try {
    return await ask()
  } catch {
    // Opened before the extension was installed: no content script yet.
    // A page the browser keeps extensions out of (its own store, say) or a closed tab: not the browser's own words.
    const no = () => {
      throw fail('refused', 'The browser doesn’t let Plaintext into this page, so it can’t fill it.')
    }
    await chrome.scripting.executeScript({ target: { tabId, frameIds: [0] }, files: CONTENT }).catch(no)
    return ask().catch(no)
  }
}

/** Fill a login into the tab. `creds(page)` gives `{ username, password }` if
 *  the login is saved for `page`, and throws if it isn't. `code()` gives the
 *  login's one-time code (or null), asked only once the page has a field for
 *  it and `creds` has passed. */
export async function fillLogin(tabId, creds, code) {
  const page = await tabPage(tabId)
  if (!page) throw fail('refused', 'Plaintext fills only web pages (http and https).')
  const c = await creds(page)
  let r = await fillLoginIn(tabId, 0, page, c, creds, code)
  // No form in the page itself: a frame of the page's own origin, whose content is the site's whoever framed it.
  // Never another origin's, even one of the same site (a tenant's subdomain in an ad's frame, say).
  if (r?.result === 'no-form') {
    for (const f of await frames(tabId, page)) {
      const got = await fillLoginIn(tabId, f.frameId, f.url, c, creds, code)
      // A frame that went away or didn't answer hides none after it.
      if (!got) continue
      r = got
      if (r.result !== 'no-form') break
    }
  }
  if (r?.result === 'moved' || r?.needActions || r?.needCode) throw fail('refused', 'The page changed before Plaintext could fill it. Try again.')
  if (r?.result === 'no-code') throw fail('no_form', 'This login has no one-time code to fill.')
  if (r?.result !== 'filled') throw fail('no_form', "Plaintext couldn't find a login form on this page.")
}

/** One frame's fill: the form's destinations and the one-time code are asked about as that frame needs them. */
async function fillLoginIn(tabId, frameId, url, c, creds, code) {
  const req = { action: 'fill', username: c.username, password: c.password, origin: new URL(url).origin }
  const ask = () => (frameId === 0 ? fillTab(tabId, req) : chrome.tabs.sendMessage(tabId, req, { frameId }).catch(() => null))
  let r = await ask()
  // The form posts somewhere else: fill only if the login is saved for that site too.
  if (r?.needActions) {
    for (const action of r.needActions) {
      if (!/^https?:\/\//i.test(action)) throw fail('refused', "This form sends what you type somewhere other than a web page, so Plaintext won't fill it.")
      await creds(action)
    }
    req.allowActions = r.needActions
    r = await ask()
  }
  if (r?.needCode) {
    req.code = (await code()) ?? ''
    r = await ask()
  }
  return r
}

/** The tab's other frames with `page`'s origin, `{ frameId, url }`, each now with the content script, which is put
 *  there only now that a fill needs it, and only there. The address is the frame's own document's, read in an
 *  extension world, where the page can't change what `location` says; a sandboxed frame (an opaque origin) and
 *  `about:blank` or `srcdoc` frames aren't listed. */
async function frames(tabId, page) {
  const origin = new URL(page).origin
  const found = await chrome.scripting
    .executeScript({ target: { tabId, allFrames: true }, func: () => (/^https?:$/.test(location.protocol) && window.origin === location.origin ? location.href : null) })
    .catch(() => [])
  const out = found.filter((f) => f.frameId !== 0 && typeof f.result === 'string' && new URL(f.result).origin === origin).map((f) => ({ frameId: f.frameId, url: f.result }))
  if (out.length) await chrome.scripting.executeScript({ target: { tabId, frameIds: out.map((f) => f.frameId) }, files: CONTENT }).catch(() => {})
  return out
}

/** A page that may take a card: https, or this computer (as browsers count a secure context). */
const secure = (url) => {
  const u = new URL(url)
  return u.protocol === 'https:' || ['localhost', '127.0.0.1', '[::1]'].includes(u.hostname) || u.hostname.endsWith('.localhost')
}

/** Fill a card's or an identity's fields (lib/fields.js `profile`): into the page, or else into a frame of the
 *  page's own origin. Never a frame from another origin, a payment provider's included. */
export async function fillForm(tabId, { kind, values }) {
  const page = await tabPage(tabId)
  if (!page) throw fail('refused', 'Plaintext fills only web pages (http and https).')
  if (kind === 'card' && !secure(page)) throw fail('refused', 'Plaintext fills cards only into secure (https) pages.')
  const req = { action: 'fillForm', kind, values, origin: new URL(page).origin }
  let r = await fillTab(tabId, req)
  if (r?.result === 'no-form') {
    for (const f of await frames(tabId, page)) {
      const got = await chrome.tabs.sendMessage(tabId, req, { frameId: f.frameId }).catch(() => null)
      if (!got) continue
      r = got
      if (r.result !== 'no-form') break
    }
  }
  if (r?.result === 'insecure') throw fail('refused', 'Plaintext fills cards only into secure (https) pages.')
  if (r?.result === 'moved') throw fail('refused', 'The page changed before Plaintext could fill it. Try again.')
  // Fields fill only in view, in the form the person is in: they may just be further down, or in another form.
  if (r?.result !== 'filled') throw fail('no_form', `Plaintext couldn't find ${kind === 'card' ? 'card' : 'name or address'} fields in view on this page. Scroll to them, click one, then fill again.`)
}

/** The kinds of item besides logins the tab's page has fields for ('card', 'identity'). */
export const formKinds = (tabId) => chrome.tabs.sendMessage(tabId, { action: 'formKinds' }, { frameId: 0 }).then((k) => (Array.isArray(k) ? k : []), () => [])

// The login last filled in each tab, so a one-time-code step after the
// password step offers that login's code first. Only an order (ids, no
// secrets): filling still checks the login is saved for the page, and a
// storage failure just leaves the order as it was.
const FILLED_FOR_MS = 10 * 60_000

export const rememberFill = (tabId, key, vault, id) => chrome.storage.session.set({ [`filled:${tabId}`]: { key, vault, id, at: Date.now() } }).catch(() => {})

/** The page's rows with the login just filled in this tab first, if it's one of them. */
export async function filledFirst(tabId, rows) {
  if (tabId == null) return rows
  const k = `filled:${tabId}`
  const f = (await chrome.storage.session.get(k).catch(() => ({})))[k]
  if (!f) return rows
  if (Date.now() - f.at > FILLED_FOR_MS) {
    chrome.storage.session.remove(k).catch(() => {})
    return rows
  }
  const i = rows.findIndex((r) => r.here && r.account === f.key && r.vault === f.vault && r.id === f.id)
  return i > 0 ? [rows[i], ...rows.slice(0, i), ...rows.slice(i + 1)] : rows
}
