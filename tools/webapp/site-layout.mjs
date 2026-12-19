// getplaintext.org in every language (board #1668, tools/site.py): each page at phone, tablet and desktop widths must
// not scroll sideways. node tools/webapp/site-layout.mjs URL [OUTDIR LANG...], run from the repository, checks every language
// against a server of docs/ (python3 -m http.server -d docs), and with OUTDIR also saves full-page screenshots of the languages named.
import { chromium } from 'playwright-core'
import { existsSync, mkdirSync, readdirSync } from 'node:fs'
const [url, out, ...shots] = process.argv.slice(2)
const langs = ['', ...readdirSync('docs').filter((d) => existsSync(`docs/${d}/docs/index.html`))]
const pages = ['', 'docs/', ...readdirSync('docs/docs', { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => `docs/${d.name}/`)]
const sizes = [[360, 780, 'phone'], [820, 1180, 'tablet'], [1366, 900, 'desktop']]
const browser = await chromium.launch({ channel: 'chrome' })
let bad = 0
for (const lang of langs) {
  for (const [w, h, tag] of sizes) {
    const page = await (await browser.newContext({ viewport: { width: w, height: h }, reducedMotion: 'reduce' })).newPage()
    page.on('pageerror', (e) => console.log(`${lang || 'en'} page error: ${e.message}`))
    for (const p of pages) {
      await page.goto(`${url}/${lang && lang + '/'}${p}`)
      const wide = await page.evaluate(() => {
        const vw = document.documentElement.clientWidth
        const over = [...document.querySelectorAll('body *')].filter((e) => {
          if (e.closest('.sky, .stage, .sr, .skip')) return false
          for (let a = e.parentElement; a; a = a.parentElement) if (getComputedStyle(a).overflowX !== 'visible') return false
          const r = e.getBoundingClientRect()
          return r.width && (r.right > vw + 1 || r.left < -1)
        }).map((e) => `${e.tagName.toLowerCase()}.${e.className}: ${e.textContent.trim().slice(0, 40)}`)
        return { scroll: document.documentElement.scrollWidth > vw + 1, over: over.slice(0, 3) }
      })
      if (wide.scroll || wide.over.length) {
        bad++
        console.log(`${lang || 'en'} /${p} ${tag}: ${wide.scroll ? 'scrolls sideways; ' : ''}${wide.over.join(' | ')}`)
      }
      if (out && shots.includes(lang || 'en') && (p === '' || p === 'docs/security/')) {
        mkdirSync(`${out}/${lang || 'en'}`, { recursive: true })
        await page.screenshot({ path: `${out}/${lang || 'en'}/${tag}-${p.replace(/\//g, '_') || 'home'}.png`, fullPage: true })
      }
    }
    await page.context().close()
  }
}
await browser.close()
console.log(bad ? `${bad} pages too wide` : 'no page scrolls sideways')
process.exit(bad ? 1 : 0)
