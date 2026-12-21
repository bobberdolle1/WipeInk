'use strict';

const requested = new URLSearchParams(location.search).get('lang');
const english = requested === 'en';
if (english) {
  document.documentElement.lang = 'en';
  document.title = 'WipeInk | Tattoo and sign editor for Rust';
  document.querySelector('link[rel=canonical]').href = document.querySelector('link[hreflang=en]').href;
  document.querySelector('meta[name=description]').content = document.querySelector('meta[property="og:description"]').content;
  for (const element of document.querySelectorAll('[data-en]')) element.textContent = element.dataset.en;
  for (const button of document.querySelectorAll('.close')) button.setAttribute('aria-label', 'Close');
}
const portable = document.querySelector('#portable');
document.querySelector('a[href="#portable"]').href = portable.href;
document.querySelector('.brand').href = location.search || './';

const split = document.querySelector('.split input');
const comparison = document.querySelector('.compare');
if (english) split.setAttribute('aria-label', 'Original print percentage');
split.disabled = false;
function updateSplit() {
  comparison.style.setProperty('--original', `${split.value}%`);
}
split.addEventListener('input', updateSplit);
updateSplit();

const shot = document.querySelector('#shot');
const image = shot.querySelector('img');
const title = shot.querySelector('b');
const views = [...shot.querySelectorAll('.views button')];
let current;
function showView(index) {
  image.src = index ? current.dataset.editor : current.href;
  image.alt = `${title.textContent}: ${views[index].textContent}`;
  views.forEach((button, i) => button.setAttribute('aria-pressed', i === index));
}
views.forEach((button, i) => button.addEventListener('click', () => showView(i)));
const video = document.querySelector('video');
for (const link of document.querySelectorAll('[data-modal]')) {
  link.addEventListener('click', event => {
    const modal = document.getElementById(link.dataset.modal);
    if (!modal.showModal || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    if (modal === shot) {
      current = link;
      title.textContent = link.querySelector('h3').textContent;
      showView(0);
    }
    modal.showModal();
    if (modal !== shot) {
      video.play().catch(error => {
        if (error.name === 'NotSupportedError') location.href = link.href;
      });
    }
  });
}
for (const modal of document.querySelectorAll('dialog')) {
  modal.querySelector('.close').addEventListener('click', () => modal.close());
  modal.addEventListener('click', event => {
    if (event.target !== modal) return;
    const rect = modal.getBoundingClientRect();
    if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) modal.close();
  });
}
document.querySelector('#demo').addEventListener('close', () => video.pause());

// v0.8.0: reject unrelated files by size before reading them into memory.
const releaseFiles = [
  {name: 'WipeInk-portable-win-x64.zip', size: 6838171, sha256: '156156d24e280a58e4e5786aa80a940f0bb094d6283762950155eff81e85e897'},
  {name: 'WipeInk.exe', size: 16573440, sha256: '47c2f9bdddb35c48451d81d872286d99e0d669c4a8e6fe76a6e445187060fa9f'}
];
const result = document.querySelector('#result');
document.querySelector('#file').addEventListener('change', async event => {
  const input = event.target;
  const file = input.files[0];
  if (!file) return;
  result.classList.remove('good');
  result.textContent = english ? 'Checking...' : 'Проверяем...';
  try {
    let match;
    if (releaseFiles.some(asset => asset.size === file.size)) {
      const digest = await crypto.subtle.digest('SHA-256', await file.arrayBuffer());
      const hex = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('');
      match = releaseFiles.find(asset => asset.sha256 === hex)?.name;
    }
    if (input.files[0] !== file) return;
    result.classList.toggle('good', Boolean(match));
    result.textContent = match
      ? `${match}: ${english ? 'SHA-256 matches' : 'SHA-256 совпадает'}.`
      : (english ? 'Not a v0.8.0 release file. Check the version before opening.' : 'Файл не совпадает с релизом v0.8.0. Проверь версию перед запуском.');
  } catch (error) {
    if (input.files[0] !== file) return;
    result.textContent = english ? 'Could not verify the file. Compare against SHA256SUMS.txt.' : 'Не удалось проверить файл. Сверь хеш с SHA256SUMS.txt.';
  }
});
