// Landing page: the agent list, the desktop and phone demo tabs, the CLI example, the mobile menu,
// and the scroll reveals, which reduced motion turns off.
(() => {
document.documentElement.classList.add('js');
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
const stage = document.querySelector('.stage');
document.querySelectorAll('[data-icon]').forEach((el) => { el.innerHTML = AW.ic(el.dataset.icon, 16); });
document.querySelectorAll('[data-session-glyph]').forEach((el) => {
  el.innerHTML = ZoesDesktop.api.glyph({ status: el.dataset.sessionGlyph });
});

// Reveal blocks as they scroll in; siblings stagger.
const REVEAL = '.intro, .faq-inner, .iphone-copy, .phone-stage, .term-window, .oss-inner > *, .download-grid, .closing-agents, .closing-inner';
const seen = new IntersectionObserver((entries) => entries.forEach((e) => {
  if (!e.isIntersecting) return;
  e.target.classList.add('in');
  seen.unobserve(e.target);
}), { rootMargin: '0px 0px -8% 0px' });
document.querySelectorAll(REVEAL).forEach((el) => {
  el.classList.add('reveal');
  const kin = [...el.parentElement.children];
  el.style.setProperty('--d', `${Math.min(kin.indexOf(el), 5) * 70}ms`);
  seen.observe(el);
});

const agents = Object.values(AW.AGENTS);
const track = document.querySelector('.agent-list');
const items = agents.map(([icon, name]) => `<span class="agent-item">${AW.ic(icon, 18)}${name}</span>`).join('');
const positions = [
  [12, 24, -9], [29, 14, 6], [86, 23, 8], [78, 79, -6], [9, 63, 7],
  [24, 82, -5], [40, 89, 4], [61, 89, -5], [91, 62, -8], [71, 14, -6],
];
document.querySelector('.closing-agents').innerHTML = agents.map(([icon], i) => {
  const [x, y, angle] = positions[i];
  return `<span class="agent-flight" style="--x:${x}%;--y:${y}%;--angle:${angle}deg;--dx:${(x - 50) * 5}px;--dy:${(y - 50) * 4}px;--delay:${i * 75}ms"><i>${AW.ic(icon, 30)}</i></span>`;
}).join('');
// Twice over, hidden from screen readers the second time, so the marquee loops without a seam.
track.innerHTML = still ? items : `${items}<span class="agent-dup" aria-hidden="true" style="display:contents">${items}</span>`;
if (!still) track.parentElement.classList.add('moving');

const features = stage.querySelector('.showcase-tabs');
const tabs = [...features.querySelectorAll('[data-go]')];
const frame = stage.querySelector('.desktop-frame');
let auto = !still;
let visible = false;
let current = tabs[0].dataset.go;
let timer;

function schedule() {
  clearTimeout(timer);
  if (!auto || !visible) return;
  const dwell = current === 'delegated' ? 15000 : (ZoesTour.length(current) ?? 6500) + 2200;
  const next = (tabs.findIndex(tab => tab.dataset.go === current) + 1) % tabs.length;
  timer = setTimeout(() => show(tabs[next].dataset.go), dwell);
}

function show(id) {
  current = id;
  const tab = tabs.find(t => t.dataset.go === id);
  tabs.forEach(t => {
    t.setAttribute('aria-selected', String(t === tab));
    t.tabIndex = t === tab ? 0 : -1;
  });
  document.getElementById('desktop-preview').setAttribute('aria-label', tab.getAttribute('aria-label'));
  ZoesDesktop.go(id);
  if (!still) ZoesTour.play(id);
  schedule();
}

if (!document.documentElement.classList.contains('demo-only')) {
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    if (visible && auto) show(current);
    else {
      if (!visible) ZoesTour.stop();
      schedule();
    }
  }, { threshold: .35 }).observe(frame);
}
tabs.forEach(tab => tab.addEventListener('click', () => {
  auto = false;
  show(tab.dataset.go);
}));

const phoneTabs = [...document.querySelectorAll('.phone-tabs [data-phone]')];
phoneTabs.forEach((t) => t.addEventListener('click', () => {
  window.ZoesPhone?.go(t.dataset.phone);
}));
document.addEventListener('phone:screen', (e) => {
  phoneTabs.forEach((t) => {
    t.setAttribute('aria-selected', String(t.dataset.phone === e.detail));
    t.tabIndex = t.dataset.phone === e.detail ? 0 : -1;
  });
  document.getElementById('phone-preview').setAttribute('aria-label', phoneTabs.find((t) => t.dataset.phone === e.detail)?.textContent || 'Zoes on iPhone');
});

const SCRIPT = [
  ['cmd', 'id=$(zoes session create --new-worktree dark-mode --provider claude \\\n    --prompt "Add a dark mode toggle to settings")'],
  ['cmd', 'zoes session list'],
  ['out', '7f3a9c2e-41d8-4b6a-9e0f-2c5d8a1b3e47  <span class="k">working</span>   claude  orbit-web      Add a dark mode toggle\n2b8e4f1a-9c3d-4e7b-8a2f-6d1c0e9b5a38  <span class="k">needsYou</span>  codex   fox-api        Cache invoice queries\n9d1c7e3b-2a4f-4c8e-b6d0-3f5a2e8c1b74  <span class="g">done</span>      claude  garden-mobile  Haptics on long press'],
  ['cmd', 'zoes session wait $id && echo ready for review'],
  ['out', '<span class="g">done</span>\nready for review'],
  ['cmd', 'zoes ticket create --project orbit-web --start "Cache the avatar images"'],
  ['out', '<span class="c">c41e8b2d-7f3a-4d9c-a1e6-5b8f2c0d7e93</span>'],
];
const code = document.querySelector('.term-body code');
const prompt = '<span class="p">❯</span> ';
code.innerHTML = SCRIPT.map(([kind, text]) => kind === 'cmd'
  ? `${prompt}<span class="c">${AW.esc(text)}</span>\n`
  : `<span class="o">${text}</span>\n\n`).join('');

document.querySelectorAll('[role="tablist"]').forEach((list) => {
  const buttons = [...list.querySelectorAll('[role="tab"]')];
  buttons.forEach((button) => {
    button.setAttribute('aria-controls', list.classList.contains('phone-tabs') ? 'phone-preview' : 'desktop-preview');
    button.tabIndex = button.getAttribute('aria-selected') === 'true' ? 0 : -1;
    button.addEventListener('keydown', (e) => {
      let index = buttons.indexOf(button);
      if (e.key === 'ArrowRight' || e.key === 'ArrowDown') index = (index + 1) % buttons.length;
      else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') index = (index + buttons.length - 1) % buttons.length;
      else if (e.key === 'Home') index = 0;
      else if (e.key === 'End') index = buttons.length - 1;
      else return;
      e.preventDefault();
      buttons[index].click();
      buttons[index].focus({ preventScroll: true });
      buttons[index].scrollIntoView({ block: 'nearest', inline: 'nearest' });
    });
  });
});

const stars = document.querySelector('[data-stars]');
fetch('https://api.github.com/repos/mingo023/zoes')
  .then((response) => response.ok ? response.json() : null)
  .then((repo) => {
    if (!Number.isInteger(repo?.stargazers_count)) return;
    const count = repo.stargazers_count.toLocaleString('en-US');
    stars.textContent = repo.stargazers_count.toLocaleString('en-US', { notation: 'compact', maximumFractionDigits: 1 });
    stars.hidden = false;
    stars.parentElement.setAttribute('aria-label', `Zoes on GitHub, ${count} stars`);
    stars.parentElement.title = `${count} GitHub stars`;
  })
  .catch(() => {});

// The header draws in once the page moves, and marks the section in view.
const header = document.querySelector('.nav');
const onScroll = () => header.classList.toggle('scrolled', scrollY > 8);
addEventListener('scroll', onScroll, { passive: true });
onScroll();
const navLinks = [...document.querySelectorAll('#primary-nav a[href^="#"]')];
const shown = new Map();
const where = new IntersectionObserver((entries) => {
  entries.forEach((e) => shown.set(e.target.id, e.isIntersecting));
  const current = navLinks.find((a) => shown.get(a.hash.slice(1)));
  navLinks.forEach((a) => a.classList.toggle('on', a === current));
}, { rootMargin: '-45% 0px -50% 0px' });
navLinks.forEach((a) => { const el = document.querySelector(a.hash); if (el) where.observe(el); });

const menu = document.querySelector('.menu-button');
const nav = document.getElementById('primary-nav');
const closeMenu = () => menu.setAttribute('aria-expanded', 'false');
menu.addEventListener('click', () => menu.setAttribute('aria-expanded', String(menu.getAttribute('aria-expanded') !== 'true')));
nav.addEventListener('click', closeMenu);
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    closeMenu();
    menu.focus();
  }
});
document.addEventListener('click', (e) => { if (!e.target.closest('.nav')) closeMenu(); });
nav.addEventListener('focusout', () => {
  setTimeout(() => { if (!document.activeElement.closest('#primary-nav, .menu-button')) closeMenu(); }, 0);
});
})();
