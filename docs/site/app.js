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

// Release v0.7.1, SHA256SUMS.txt. Pin the digests to the same build as the download link.
const hashes = new Map([
  ['a1f2f4b19e959017175daa9b423b5c56c1adc82b7fa1b9c850a24d3af3272762', 'WipeInk-portable-win-x64.zip'],
  ['98e16e258261c968acf52fca4e1fb3868b57eebc927c6e1a4bb1bb8c832287c4', 'WipeInk.exe']
]);
const result = document.querySelector('#result');
document.querySelector('#file').addEventListener('change', async event => {
  const input = event.target;
  const file = input.files[0];
  if (!file) return;
  result.classList.remove('good');
  result.textContent = english ? 'Checking...' : 'Проверяем...';
  try {
    let match;
    if (file.size === 6946787 || file.size === 16188928) {
      const digest = await crypto.subtle.digest('SHA-256', await file.arrayBuffer());
      const hex = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('');
      match = hashes.get(hex);
    }
    if (input.files[0] !== file) return;
    result.classList.toggle('good', Boolean(match));
    result.textContent = match
      ? `${match}: ${english ? 'SHA-256 matches' : 'SHA-256 совпадает'}.`
      : (english ? 'Not a v0.7.1 release file. Check the version before opening.' : 'Файл не совпадает с релизом v0.7.1. Проверь версию перед запуском.');
  } catch (error) {
    if (input.files[0] !== file) return;
    result.textContent = english ? 'Could not verify the file. Compare against SHA256SUMS.txt.' : 'Не удалось проверить файл. Сверь хеш с SHA256SUMS.txt.';
  }
});
