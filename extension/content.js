// Runs in web pages' top frames, and in a tab's other frames only when a fill
// finds no form in the top one (the background injects it then; there it only
// fills). It never sees a saved secret until the user picks an item in
// Plaintext's own popup or presses the shortcut; it only fills and tells the
// background about a submitted login, which the user then saves from the popup.
// Nothing it shows depends on what's saved. Its little UI lives in a closed
// shadow root and acts only on real clicks (isTrusted).
;(() => {
  // A sandboxed document (a CSP sandbox, or a sandboxed frame) has an opaque origin whatever its address says, so a
  // site's uploads served that way are not the site: nothing here runs there, as in passkeys-relay.js.
  if (globalThis.__plaintext || window.origin !== location.origin) return
  globalThis.__plaintext = true
  const TOP = window.top === window

  const ask = (msg) => chrome.runtime.sendMessage(msg).then((r) => r?.ok ?? null, () => null)

  // ---------- Finding fields ----------

  function shown(el) {
    const r = el.getBoundingClientRect()
    return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== 'hidden'
  }
  const usable = (el) => !el.disabled && !el.readOnly && shown(el)
  // A password box marked as a one-time-code field is the code's, not the password's.
  const passwords = (scope = document) => [...scope.querySelectorAll('input[type=password]')].filter((i) => usable(i) && !codeLike(i))
  const TEXTY = ['text', 'email', 'tel', '']

  // A one-time-code field: marked so, or a short numeric field named for it
  // (not a card's security code, a postcode or a promo code). Never one box of
  // a code split over one box per digit.
  const CODE_NAME = /^(otp|totp|2fa|mfa|tfa|code|one[-_]?time[-_]?(code|password)|(otp|totp|2fa|mfa|tfa|auth|authentication|two[-_]?factor)[-_]?(code|token))$/i
  function codeLike(i) {
    if (i.maxLength > 0 && i.maxLength < 4) return false
    if (/\bone-time-code\b/.test(i.autocomplete)) return true
    const numeric = i.inputMode === 'numeric' || ['tel', 'number'].includes(i.type) || /\\d|0-9/.test(i.pattern)
    return [...TEXTY, 'number'].includes(i.type) && numeric && !(i.maxLength > 10) && (CODE_NAME.test(i.name) || CODE_NAME.test(i.id))
  }
  /** The page's one-time-code field, if it has exactly one. */
  function codeField() {
    const found = [...document.querySelectorAll('input')].filter((i) => usable(i) && codeLike(i))
    return found.length === 1 ? found[0] : null
  }

  /** The username field that goes with a password field (or the page's only one). */
  function usernameFor(pw) {
    const scope = pw?.form ?? document
    const inputs = [...scope.querySelectorAll('input')].filter((i) => usable(i) && (i === pw || (TEXTY.includes(i.type) && !codeLike(i))))
    const before = pw ? inputs.slice(0, inputs.indexOf(pw)).reverse() : inputs
    const texty = before.filter((i) => i !== pw)
    const named = texty.find((i) => /username|email/.test(i.autocomplete)) ?? texty.find((i) => /user|mail|login/i.test(`${i.name} ${i.id}`))
    // Without a password field (a username-first page), only a field that says what it is.
    return named ?? (pw ? (texty[0] ?? null) : null)
  }

  // Each field's value as the person last made it, typing or pasting text in (or as Plaintext filled its password),
  // so a password a page's script put there is never offered as an update of a saved login. The page's own listeners
  // can run before and after these and change the field, or the caret, around the person's edit, so an edit counts
  // only when what it leaves is exactly what the field held before it, as the person made it, with the text the
  // browser said was going in added at the end, or taken off the end (`edited`): nothing else. Setting the value never
  // counts, nor execCommand, whose input event is trusted but comes with no beforeinput.
  const made = new WeakMap()
  const edits = new WeakMap()
  const composing = new WeakMap()
  // An empty field is clean too, whoever emptied it (a sign-in page clears a refused password): what's typed into it is
  // all the person's.
  const clean = (t) => t.value === '' || made.get(t) === t.value
  document.addEventListener(
    'compositionstart',
    (e) => {
      const t = e.target
      if (!e.isTrusted || !(t instanceof HTMLInputElement)) return
      const all = t.value && t.selectionStart === 0 && t.selectionEnd === t.value.length
      composing.set(t, all ? '' : clean(t) && t.selectionStart === t.value.length && t.selectionEnd === t.value.length ? t.value : null)
    },
    true,
  )
  document.addEventListener(
    'beforeinput',
    (e) => {
      const t = e.target
      if (!e.isTrusted || !(t instanceof HTMLInputElement)) return
      // Dropped text is the page's choice (it sets what a drag carries), so it never counts. A field drops the line
      // breaks a paste ends with and makes the others spaces, so they're taken the same way here.
      const raw = e.inputType === 'insertFromDrop' ? null : (e.data ?? e.dataTransfer?.getData('text/plain') ?? (/^delete/.test(e.inputType) ? '' : null))
      const data = raw?.replace(/[\r\n]+$/, '').replace(/\r\n|\r|\n/g, ' ') ?? null
      // The last edit never went in (the page cancelled it, or a maxlength held it back): what's left isn't all the
      // person typed.
      if (edits.get(t)) made.delete(t)
      edits.set(t, data == null ? null : { before: t.value, data, start: t.selectionStart, end: t.selectionEnd, clean: clean(t), type: e.inputType, base: composing.get(t) })
    },
    true,
  )
  document.addEventListener(
    'input',
    (e) => {
      const t = e.target
      if (!(t instanceof HTMLInputElement) || !e.isTrusted) return
      const edit = edits.get(t)
      edits.delete(t)
      // A paste the field's maxlength cut short went in as far as it fits.
      const fits = edit && t.maxLength > 0 && t.value.length === t.maxLength && { ...edit, data: edit.data.slice(0, t.maxLength - (edit.start === 0 && edit.end === edit.before.length ? 0 : edit.before.length)) }
      if (edit && (FIELDS.edited(edit, t.value) || (fits && FIELDS.edited(fits, t.value)))) made.set(t, t.value)
      else made.delete(t)
    },
    true,
  )

  /** `mine`: a password Plaintext filled, which counts as the person's (a username or code it filled doesn't, so a
   *  page that makes that field a password field can't have it offered as one). */
  function setValue(el, value, mine) {
    el.focus()
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value)
    if (mine) made.set(el, value)
    else made.delete(el)
    el.dispatchEvent(new Event('input', { bubbles: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }

  // Where the form can send what's filled: its action and every submit
  // button's formaction, as the browser resolves them (<base> included), read
  // through the prototypes so fields named "action" can't stand in for them.
  const getter = (proto, name) => Object.getOwnPropertyDescriptor(proto, name).get
  const formActionOf = getter(HTMLFormElement.prototype, 'action')
  const formElements = getter(HTMLFormElement.prototype, 'elements')
  const buttonAction = getter(HTMLButtonElement.prototype, 'formAction')
  const inputAction = getter(HTMLInputElement.prototype, 'formAction')
  function destinations(el) {
    const form = el?.form
    if (!form) return []
    const out = new Set([formActionOf.call(form)])
    // Every control of the form, including buttons outside it that join with
    // form="…" (image inputs aren't in `elements`, so they're looked up too).
    for (const b of [...formElements.call(form), ...document.querySelectorAll('input[type=image]')]) {
      if (b.form !== form) continue
      if (b instanceof HTMLButtonElement || (b instanceof HTMLInputElement && /^(submit|image)$/.test(b.type))) {
        out.add((b instanceof HTMLButtonElement ? buttonAction : inputAction).call(b))
      }
    }
    return [...out]
  }

  /** The fields a fill fills: the password, the username and the one-time
   *  code, which goes with the login's own form, or alone on a code step (where
   *  a username field elsewhere, say a newsletter's, isn't the login's). */
  function loginFields() {
    const pw = passwords().find((p) => !/new-password/.test(p.autocomplete)) ?? null
    const code = codeField()
    let user = usernameFor(pw)
    // On a code step, a username field in another form is the login's only if
    // it's marked as one (a newsletter's email, say, isn't) and the code field
    // isn't (then it's an invite or promo code, and the page is the username step).
    if (!pw && code && user && user.form !== code.form && !(/\busername\b/.test(user.autocomplete) && !/\bone-time-code\b/.test(code.autocomplete))) user = null
    const login = pw ?? user
    return { pw, user, otp: code && (!login || code.form === login.form) ? code : null }
  }

  /** Fill the login form, and the one-time-code field. The background has
   *  checked the item belongs to this page, and sends the code (`''` when the
   *  login has none) only once this asks for it. */
  /** This document is the page `origin` names: not one that navigated since, and not a sandboxed one (whose
   *  origin is opaque whatever its address says). */
  const at = (origin) => location.origin === origin && window.origin === origin

  function fill({ username, password, code, origin, allowActions = [] }) {
    if (!at(origin)) return { result: 'moved' }
    const { pw, user, otp } = loginFields()
    // The username too when it's outside the password's form: where it goes is checked as well.
    const targets = [...new Set([pw, user, otp].filter(Boolean))]
    if (!targets.length) return { result: 'no-form' }
    // Anything but this origin (another site, mailto:) needs the background's say-so.
    // javascript: sends nothing anywhere; the page's own script handles the form.
    const elsewhere = [...new Set(targets.flatMap(destinations))].filter((u) => !/^javascript:/i.test(u) && (!/^https?:/i.test(u) || new URL(u).origin !== location.origin))
    if (elsewhere.some((u) => !allowActions.includes(u))) return { needActions: elsewhere }
    if (otp && code == null) return { needCode: true }
    // A code step on its own, for a login without a code.
    if (!pw && !user && !code) return { result: 'no-code' }
    if (user && username) setValue(user, username)
    if (pw && password) setValue(pw, password, true)
    if (otp && code) setValue(otp, code)
    return { result: 'filled' }
  }

  /** New-password fields: marked as such, or a pair (new + confirm). */
  function newPasswordFields() {
    const all = passwords()
    const marked = all.filter((p) => p.autocomplete === 'new-password')
    if (marked.length) return marked
    for (const p of all) {
      const inForm = passwords(p.form ?? document)
      // Never a change-password form's current password.
      if (inForm.length === 2 && !inForm.some((f) => /current-password/.test(f.autocomplete))) return inForm
    }
    return all.length === 1 && !/current-password/.test(all[0].autocomplete) ? all : []
  }

  /** A field that's clearly for a new password: marked so, or one of a form's
   *  new + confirm pair (not a change-password form's current one). */
  function signupField(f) {
    if (!(f instanceof HTMLInputElement) || f.type !== 'password' || !usable(f)) return false
    if (/new-password/.test(f.autocomplete)) return true
    const inForm = f.form ? passwords(f.form) : []
    return inForm.length === 2 && !inForm.some((p) => /current-password/.test(p.autocomplete))
  }

  // ---------- Cards, identities and addresses (lib/fields.js) ----------

  const FIELDS = globalThis.plaintextFields
  /** Seen, not just laid out: no field that's transparent or nearly, hidden by style, tiny, in tiny or see-through
   *  text or text the colour of what's behind it, clipped away by what holds it, outside its own form's box, or
   *  mostly out of the window now or covered by something that takes clicks, which a page could use to collect more than the person
   *  sees going in. So a field further down the page fills only once it's scrolled into view. In a frame it must show
   *  within the frame's view, and the frame itself is held to the same, where the field is, in its parent and up to
   *  the top: these frames have the page's own origin, so their parents can be read, and a frame whose parent can't
   *  be (one inside another site's frame) fills nothing. */
  function seen(el) {
    let r = el.getBoundingClientRect()
    if (!inView(el, r)) return false
    for (let w = el.ownerDocument.defaultView; w !== w.top; w = w.parent) {
      let frame = null
      try {
        frame = w.frameElement
      } catch {}
      if (!frame) return false
      // The frame's content box, where its page is drawn, which must be drawn at its own size: not scaled down by a
      // transform or zoom, which would shrink its fields past what's measured inside it.
      const f = frame.getBoundingClientRect()
      const cs = frame.ownerDocument.defaultView.getComputedStyle(frame)
      const px = (p) => parseFloat(cs[p]) || 0
      const [cl, ct] = [f.left + px('borderLeftWidth') + px('paddingLeft'), f.top + px('borderTopWidth') + px('paddingTop')]
      const [cr, cb] = [f.right - px('borderRightWidth') - px('paddingRight'), f.bottom - px('borderBottomWidth') - px('paddingBottom')]
      if (Math.abs(cr - cl - w.innerWidth) > 2 || Math.abs(cb - ct - w.innerHeight) > 2) return false
      // Nor flipped, rotated or skewed by it or what holds it, which keeps the box's size but draws the fields
      // elsewhere in it than the checks below look.
      for (let a = frame; a; a = a.parentElement) {
        const st = frame.ownerDocument.defaultView.getComputedStyle(a)
        const m = new DOMMatrix(st.transform === 'none' ? undefined : st.transform)
        if (m.a <= 0 || m.d <= 0 || m.b !== 0 || m.c !== 0 || (st.rotate && st.rotate !== 'none') || /-/.test(st.scale ?? '')) return false
      }
      // The field's box as the parent lays it out, cut to that content box: at least 8px of it must show there, so a
      // frame clipped, covered or cut short just where the field is (or a speck of a frame) doesn't pass.
      const [left, top, right, bottom] = [Math.max(r.left + cl, cl), Math.max(r.top + ct, ct), Math.min(r.right + cl, cr), Math.min(r.bottom + ct, cb)]
      if (right - left < 8 || bottom - top < 8) return false
      r = { left, top, right, bottom, width: right - left, height: bottom - top }
      if (!inView(frame, r)) return false
    }
    return true
  }
  /** `seen` within the element's own document, for the box `r` (the element's, or a field's within a frame). */
  function inView(el, r) {
    const d = el.ownerDocument
    const w = d.defaultView
    if (r.width < 8 || r.height < 8 || w.getComputedStyle(el).visibility === 'hidden') return false
    if (!(el.checkVisibility?.({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true }) ?? true)) return false
    const doc = d.documentElement
    const hides = (o) => o === 'hidden' || o === 'clip'
    // 9 points across it, for the cover check below: one out of the window as it shows now counts as covered.
    const points = [0.25, 0.5, 0.75].flatMap((fx) => [0.25, 0.5, 0.75].map((fy) => [r.left + r.width * fx, r.top + r.height * fy]))
    const out = ([x, y]) => x < 0 || y < 0 || x >= w.innerWidth || y >= w.innerHeight
    // Text drawn in a (nearly) transparent colour can't be read going in. Not a frame's: its own page draws its text.
    const alpha = (c) => {
      if (!c || c === 'transparent') return 0
      const m = /^rgba\(/.test(c) ? /,\s*([^,]+?)(%?)\)$/.exec(c) : /\/\s*([^/]+?)(%?)\)$/.exec(c)
      return m ? Number(m[1]) / (m[2] ? 100 : 1) : 1
    }
    const clear = (c) => !(alpha(c) >= 0.1) // NaN too: an alpha of `none` draws nothing
    const own = w.getComputedStyle(el)
    if (el.localName !== 'iframe') {
      if (clear(own.color) || (own.webkitTextFillColor && clear(own.webkitTextFillColor))) return false
      // Nor text too small to read: its size as drawn, a transform's scale (the smaller way, if squashed) included.
      const box = el.getBoundingClientRect()
      const drawn = Math.min(el.offsetHeight ? box.height / el.offsetHeight : 1, el.offsetWidth ? box.width / el.offsetWidth : 1)
      if (parseFloat(own.fontSize) * drawn < 6) return false
      // Nor text the colour of what's behind it, or nearly. (A colour that can't be read here isn't held against it.)
      const ink = colour(own.webkitTextFillColor || own.color)
      const backs = ink && backdrop(el, box)
      if (backs === false || backs?.some((back) => FIELDS.contrast(FIELDS.over(ink, back), back) < 1.5)) return false
    }
    // Inside its own form's box: not moved far away from the form it sits in (a field 20000px below it, say).
    // (A field joined to a form from elsewhere with form="…" isn't inside its box, and isn't held to it.)
    const box = el.form?.contains(el) && el.form.getBoundingClientRect()
    if (box?.width && box.height && (r.right <= box.left || r.left >= box.right || r.bottom <= box.top || r.top >= box.bottom)) return false
    let opacity = 1
    for (let a = el; a && a !== doc; a = a.parentElement) {
      const cs = w.getComputedStyle(a)
      opacity *= Number(cs.opacity)
      // A filter's opacity() fades as the property does. Any mask counts as hiding it: what one leaves drawn (its
      // mode, size, stops) is past telling here, so a panel with a fading edge doesn't fill either.
      for (const [, n, pct] of (cs.filter ?? '').matchAll(/opacity\(([^)%]+)(%?)\)/g)) opacity *= Number(n) / (pct ? 100 : 1)
      const mask = [cs.maskImage || cs.webkitMaskImage, cs.webkitMaskBoxImage].some((m) => m && m !== 'none')
      if (opacity < 0.1 || mask || cs.clipPath !== 'none' || (cs.clip && cs.clip !== 'auto')) return false
      // Clipped away by a box that hides what overflows it (one that scrolls lets the person get there; the
      // body's overflow is usually the window's, which the check above covers).
      if (a !== el && a !== d.body && (hides(cs.overflowX) || hides(cs.overflowY))) {
        const b = a.getBoundingClientRect()
        if (Math.min(r.right, b.right) - Math.max(r.left, b.left) < 8 || Math.min(r.bottom, b.bottom) - Math.max(r.top, b.top) < 8) return false
      }
    }
    // In view and not covered: of the 9 points across it, at most half are out of the window or have something drawn
    // over the field there. Only its own labels may sit over it (a floating label), and only where they paint nothing
    // (no background, border, shadow or image, nor one of their own pieces that does).
    const labels = [...(el.labels ?? [])]
    const paints = (a) =>
      /^(img|svg|canvas|video|picture|object|embed|iframe)$/.test(a.localName) ||
      [undefined, '::before', '::after'].some((p) => {
        const cs = w.getComputedStyle(a, p)
        const border = ['Top', 'Right', 'Bottom', 'Left'].some((s) => parseFloat(cs[`border${s}Width`]) > 0 && !clear(cs[`border${s}Color`]))
        return !clear(cs.backgroundColor) || cs.backgroundImage !== 'none' || (p === undefined && (border || cs.boxShadow !== 'none' || (cs.backdropFilter ?? 'none') !== 'none'))
      })
    let covered = points.filter(out).length
    for (const [x, y] of points.filter((pt) => !out(pt))) {
      for (const a of d.elementsFromPoint(x, y)) {
        if (a === el || el.contains(a)) break // (a list box's option is drawn over it)
        if (!labels.some((l) => l.contains(a)) || paints(a)) {
          covered++
          break
        }
      }
    }
    return covered * 2 <= points.length
  }
  /** A computed colour as [r, g, b, a], whatever its colour space (a canvas converts what isn't rgb()), or null. */
  let pen = null
  function colour(c) {
    const quick = FIELDS.rgba(c)
    if (quick) return quick
    try {
      pen ??= Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', { willReadFrequently: true })
      pen.clearRect(0, 0, 1, 1)
      pen.fillStyle = '#010203'
      pen.fillStyle = c
      if (pen.fillStyle === '#010203') return null // not a colour the canvas knows
      pen.fillRect(0, 0, 1, 1)
      const [r, g, b, a] = pen.getImageData(0, 0, 1, 1).data
      return [r, g, b, a / 255]
    } catch {
      return null
    }
  }
  /** The opaque colours that may be behind `el`'s text: its own background over those drawn below it where it is
   *  (in its box `r`, its middle or another point of it in the window), composited up from the first opaque one, or
   *  the page's canvas; one for each colour a gradient among them may draw there (false when that's more than 64).
   *  An image (or a colour that can't be read) is past telling, so then null. */
  function backdrop(el, r) {
    const d = el.ownerDocument
    const w = d.defaultView
    const at = [[0.5, 0.5], [0.25, 0.25], [0.75, 0.75], [0.25, 0.75], [0.75, 0.25]].map(([fx, fy]) => [r.left + r.width * fx, r.top + r.height * fy]).find(([x, y]) => x >= 0 && y >= 0 && x < w.innerWidth && y < w.innerHeight)
    const stack = at ? d.elementsFromPoint(...at) : []
    const below = stack.includes(el) ? stack.slice(stack.indexOf(el)) : [el]
    // Each layer, top first, as the colours it may draw there: a gradient may draw any of its colours (and where it's
    // sized smaller than its box, none of them).
    const layers = []
    for (const a of below) {
      const cs = w.getComputedStyle(a)
      const image = cs.backgroundImage
      const c = colour(cs.backgroundColor)
      if (!c) return null
      if (image !== 'none') {
        if (/url\(|image-set|element\(|paint\(|cross-fade/.test(image)) return null
        const stops = [...image.matchAll(/(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\([^()]*\)|transparent/g)].map((m) => colour(m[0]))
        if (!stops.length || stops.some((x) => !x)) return null
        const each = [...new Map(stops.map((x) => [x.join(), x])).values()]
        layers.push(/^auto( auto)?$/.test(cs.backgroundSize) ? each : [...each, [0, 0, 0, 0]])
      }
      if (c[3] > 0) layers.push([c])
      if (c[3] >= 1) break
    }
    // The canvas is dark where the page asks for a dark colour scheme (by CSS or its <meta>) and the person prefers
    // dark, or the page has only a dark one.
    const css = w.getComputedStyle(d.documentElement).colorScheme
    const scheme = css && css !== 'normal' ? css : (d.querySelector('meta[name="color-scheme" i]')?.content ?? '')
    const dark = /dark/.test(scheme) && (!/light/.test(scheme) || w.matchMedia('(prefers-color-scheme: dark)').matches)
    // Every combination of the layers' colours; more than 64 is a page making it hard to tell, so the field isn't seen.
    const backs = layers.reduceRight((unders, tops) => (unders.length * tops.length > 64 ? [] : unders.flatMap((u) => tops.map((t) => FIELDS.over(t, u)))), [dark ? [18, 18, 18, 1] : [255, 255, 255, 1]])
    return backs.length ? backs : false
  }
  function describe(el) {
    const label = [...(el.labels ?? [])].map((l) => l.textContent).join(' ') || el.getAttribute('aria-label') || ''
    return { tag: el.localName, type: el.localName === 'input' ? el.type : undefined, autocomplete: el.getAttribute('autocomplete') ?? '', name: el.name, id: el.id, label: label.trim().slice(0, 100), placeholder: el.placeholder ?? '', maxLength: el.maxLength }
  }
  /** The page's fields for `kind` ('card' or 'identity'), each with its token: only those of the form the person is
   *  in (the focused field's, even one with none of them, a search box's say), or with no field focused, of the only
   *  form that has any, so a page can't
   *  have a fill reach another form than the one in front of the person. Fields in no form count as one form. */
  function profileFields(kind) {
    const found = [...document.querySelectorAll('input, select, textarea')]
      .filter((el) => !el.disabled && !el.readOnly && seen(el) && !(el.localName === 'input' && codeLike(el)))
      .map((el) => [el, FIELDS.classify(describe(el))])
      .filter(([, t]) => t && FIELDS.KIND[t] === kind)
    // A focused button or box to tick isn't where the person types, so it doesn't choose the form.
    const focused = document.activeElement
    const typing = focused?.matches?.('input:not([type=button], [type=submit], [type=reset], [type=image], [type=checkbox], [type=radio], [type=file], [type=range], [type=color]), select, textarea')
    const forms = new Set(found.map(([el]) => el.form))
    const form = typing ? focused.form : forms.size === 1 ? [...forms][0] : undefined
    return found.filter(([el]) => el.form === form)
  }
  const setters = new Map([HTMLInputElement, HTMLSelectElement, HTMLTextAreaElement].map((C) => [C.prototype, Object.getOwnPropertyDescriptor(C.prototype, 'value').set]))
  function setAny(el, value) {
    el.focus()
    const set = setters.get(Object.getPrototypeOf(el))
    if (set) set.call(el, value)
    else el.value = value
    el.dispatchEvent(new Event('input', { bubbles: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }

  /** Fill a card's or an identity's fields. A card's go only into a secure page (https, or this computer). */
  function fillForm({ kind, values, origin }) {
    if (!at(origin)) return { result: 'moved' }
    if (kind === 'card' && !isSecureContext) return { result: 'insecure' }
    let n = 0
    for (const [el, token] of profileFields(kind)) {
      const text = FIELDS.value(token, values, describe(el))
      if (!text) continue
      if (el.localName === 'select') {
        const i = FIELDS.option(token, text, [...el.options].map((o) => ({ value: o.value, text: o.text })))
        if (i < 0) continue
        setAny(el, el.options[i].value)
      } else {
        setAny(el, text)
      }
      n++
    }
    return { result: n ? 'filled' : 'no-form' }
  }

  chrome.runtime.onMessage.addListener((msg, sender, reply) => {
    if (sender.id !== chrome.runtime.id || sender.tab) return false
    if (msg.action === 'fill') reply(fill(msg))
    if (msg.action === 'fillForm') reply(fillForm(msg))
    // Which kinds of item this page has fields for, so the popup offers to fill them.
    // A card's number, or two fields of an identity's (a login's email field alone isn't an address form).
    if (msg.action === 'formKinds') {
      const card = isSecureContext && profileFields('card').some(([, t]) => t === 'cc-number')
      const identity = new Set(profileFields('identity').map(([, t]) => t)).size >= 2
      reply([card && 'card', identity && 'identity'].filter(Boolean))
    }
    if (TOP && msg.action === 'signupField') reply(signupField(document.activeElement))
    if (TOP && msg.action === 'fillNew') {
      const fields = newPasswordFields()
      for (const f of fields) setValue(f, msg.password, true)
      // Who the new login is for, if the page has it already, so it can be offered for saving now.
      reply({ result: fields.length ? 'filled' : 'no-form', username: fields.length ? (usernameFor(fields[0])?.value ?? '') : '' })
    }
    return false
  })

  // The rest is the top frame's: other frames only fill.
  if (!TOP) return

  // ---------- Noticing a submitted login ----------

  const SUBMITS = /log\s?in|sign\s?(in|up|on)|continue|next|submit|register|create|join|save/i
  let lastSent = ''
  function submitted(scope) {
    const filled = passwords(scope ?? document).filter((p) => p.value)
    if (!filled.length) return
    // Sign-up and change forms: the new password (the marked one, or the last).
    const pw = filled.find((p) => p.autocomplete === 'new-password') ?? filled[filled.length - 1]
    const username = usernameFor(pw)?.value ?? ''
    // `typed`: the person's own (or Plaintext's), so it may update a saved login; a new one is only ever saved.
    const typed = made.get(pw) === pw.value && !edits.get(pw)
    const key = `${username}\n${pw.value}\n${typed}`
    if (key === lastSent) return
    lastSent = key
    ask({ action: 'submitted', username, password: pw.value, typed })
  }
  document.addEventListener('submit', (e) => e.isTrusted && submitted(e.target), true)
  document.addEventListener(
    'click',
    (e) => {
      const b = e.isTrusted && e.target.closest?.('button, input[type=submit], input[type=button], [role=button]')
      if (!b) return
      // In a form, its submit button; elsewhere (script-driven sign-ins) one that says so.
      const form = b.form ?? b.closest('form')
      if (form ? b.type === 'submit' : SUBMITS.test(b.textContent || b.value || '')) submitted(form ?? document)
    },
    true,
  )
  document.addEventListener('keydown', (e) => e.isTrusted && e.key === 'Enter' && e.target?.type === 'password' && submitted(e.target.form ?? document), true)

  // ---------- Plaintext's own bits of UI ----------

  const host = document.createElement('plaintext-ui')
  for (const [k, v] of Object.entries({ all: 'initial', position: 'fixed', 'z-index': '2147483647', top: '0', left: '0', width: '0', height: '0', opacity: '1', visibility: 'visible', display: 'block' })) {
    host.style.setProperty(k, v, 'important')
  }
  const root = host.attachShadow({ mode: 'closed' })
  const style = document.createElement('style')
  style.textContent = `
    :host { color-scheme: light dark; }
    .toast { position: fixed; top: 16px; right: 16px; width: 320px; box-sizing: border-box; padding: 14px 16px; border-radius: 12px;
      font: 14px/1.4 system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; background: #fbfbf8; color: #1b1b19;
      border: 1px solid #e4e3dc; box-shadow: 0 8px 30px rgba(0,0,0,.18); }
    .toast p { margin: 0; }
    .row { display: flex; justify-content: flex-end; margin-top: 12px; }
    button { font: inherit; border-radius: 8px; padding: 6px 14px; min-height: 32px; cursor: pointer; border: 1px solid #e4e3dc; background: #f3f2ec; color: #1b1b19; }
    .mark { position: fixed; width: 22px; height: 22px; padding: 0; min-height: 0; border: 0; border-radius: 6px; background: #1f7a4d; color: #fff; display: grid; place-items: center; }
    .mark svg { width: 14px; height: 14px; }
    @media (prefers-color-scheme: dark) {
      .toast { background: #191917; color: #ecebe5; border-color: #282825; }
      button { background: #1d1d1b; color: #ecebe5; border-color: #282825; } .mark { background: #4cc38a; color: #0d1f16; }
    }`
  root.append(style)
  const attach = () => host.isConnected || document.documentElement.append(host)

  let toastEl = null
  function closeToast() {
    toastEl?.remove()
    toastEl = null
  }
  /** A note with a Close button (only for the mark's fallback below). */
  function note(text) {
    closeToast()
    attach()
    toastEl = document.createElement('div')
    toastEl.className = 'toast'
    toastEl.setAttribute('role', 'status')
    const p = document.createElement('p')
    p.textContent = text
    const close = document.createElement('button')
    close.textContent = 'Close'
    close.addEventListener('click', (e) => e.isTrusted && closeToast())
    const row = document.createElement('div')
    row.className = 'row'
    row.append(close)
    toastEl.append(p, row)
    root.append(toastEl)
  }

  // Lets the background show a waiting save on the toolbar button again after
  // the sign-in navigated (browsers clear the badge then).
  ask({ action: 'loaded' })

  // ---------- The mark in login fields ----------

  const NS = 'http://www.w3.org/2000/svg'
  const mark = document.createElement('button')
  mark.className = 'mark'
  mark.setAttribute('aria-label', 'Fill with Plaintext')
  mark.title = 'Fill with Plaintext'
  const svg = document.createElementNS(NS, 'svg')
  svg.setAttribute('viewBox', '0 0 32 32')
  for (const [tag, attrs] of [['circle', { cx: 16, cy: 13, r: 4.5 }], ['path', { d: 'M13.6 15.5h4.8l1.4 9h-7.6z' }]]) {
    const e = document.createElementNS(NS, tag)
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v)
    e.setAttribute('fill', 'currentColor')
    svg.append(e)
  }
  mark.append(svg)
  let field = null
  // Keep the field focused while the mark is clicked.
  mark.addEventListener('mousedown', (e) => e.preventDefault())
  mark.addEventListener('click', async (e) => {
    if (!e.isTrusted) return
    // Filling happens in Plaintext's own popup, which a page can't cover or restyle.
    const opened = await ask({ action: 'openPopup' })
    if (opened === 'menu') note('Open Plaintext from the browser’s menu, under Extensions, to choose a login.')
    else if (!opened) {
      const keys = navigator.platform.startsWith('Mac') ? '⌘⇧L' : 'Ctrl+Shift+L'
      note(`Click Plaintext in the toolbar to choose a login, or press ${keys} to fill the best one.`)
    }
  })
  function place() {
    if (!field?.isConnected) return hideMark()
    const r = field.getBoundingClientRect()
    mark.style.top = `${r.top + (r.height - 22) / 2}px`
    mark.style.left = `${r.right - 28}px`
  }
  function hideMark() {
    mark.remove()
    field = null
  }
  document.addEventListener(
    'focusin',
    (e) => {
      const t = e.target
      if (!(t instanceof HTMLInputElement) || !usable(t)) return
      const isLogin = t.type === 'password' || (TEXTY.includes(t.type) && passwords(t.form ?? document).length && usernameFor(passwords(t.form ?? document)[0]) === t) || (codeLike(t) && loginFields().otp === t)
      if (!isLogin || t.getBoundingClientRect().width < 80) return
      field = t
      attach()
      root.append(mark)
      place()
    },
    true,
  )
  document.addEventListener('focusout', () => setTimeout(() => document.activeElement !== field && hideMark(), 150), true)
  addEventListener('scroll', place, { passive: true, capture: true })
  addEventListener('resize', place, { passive: true })
})()
