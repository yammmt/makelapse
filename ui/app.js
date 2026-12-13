const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = id => document.getElementById(id);
let sequence, destination, busy = false;

function status(message = '') {
  $('status').textContent = String(message);
}
function settings() {
  return {
    fps: Number(document.querySelector('[name=fps]:checked').value),
    original: $('original').checked,
    metadata: $('metadata').checked,
    gps: $('gps').checked,
  };
}
function update() {
  $('options').disabled = $('folder').disabled = busy;
  $('create').disabled = $('save').disabled = busy || !sequence;
  if (!sequence) return;
  const { fps, original } = settings();
  const size = original ? sequence.original : sequence.hd;
  $('summary').textContent = [size.join(' × '), fps + ' fps',
    (sequence.count / fps).toFixed(2) + ' 秒'].join('　·　');
  $('path').textContent = $('path').title = destination;
}
function result(ready) {
  $('play').hidden = $('finder').hidden = !ready;
}
async function load(folder) {
  if (busy || !folder) return;
  busy = true;
  result(false);
  update();
  status('画像を確認中…');
  try {
    sequence = await invoke('inspect', { folder });
    destination = sequence.output;
    $('source').textContent = folder.split('/').pop();
    $('folder').title = folder;
    $('details').textContent = sequence.count + ' 枚　·　' + sequence.original.join(' × ') + ' px　·　クリックして変更';
    $('gps').checked = false;
    $('gps').disabled = !sequence.gps;
    status(sequence.mixed ? '画像サイズが混在しています。先頭画像のサイズを基準にします。' : '');
  } catch (e) {
    status(e);
  } finally {
    busy = false;
    update();
  }
}
$('folder').onclick = async () => load(await invoke('choose'));
$('options').onchange = () => { result(false); status(); update(); };
$('save').onclick = async () => {
  const path = await invoke('save_as', { path: destination });
  if (path) {
    destination = path;
    result(false);
    status();
    update();
  }
};
$('create').onclick = async () => {
  if (!sequence || busy) return;
  busy = true;
  result(false);
  update();
  $('progress').max = sequence.count;
  $('progress').value = 0;
  $('progress').hidden = $('cancel').hidden = false;
  $('cancel').disabled = false;
  $('create').hidden = true;
  status('動画を作成中…');
  try {
    await invoke('create', { settings: settings(), dest: destination });
    status('動画を保存しました');
    result(true);
  } catch (e) {
    status(e);
  } finally {
    busy = false;
    $('progress').hidden = $('cancel').hidden = true;
    $('create').hidden = false;
    update();
  }
};
$('cancel').onclick = () => {
  $('cancel').disabled = true;
  status('中止しています…');
  invoke('cancel').catch(status);
};
$('play').onclick = () => invoke('show', { reveal: false }).catch(status);
$('finder').onclick = () => invoke('show', { reveal: true }).catch(status);
listen('frames', ({ payload }) => {
  if (!busy || $('cancel').disabled) return;
  $('progress').value = payload;
  status(payload === sequence.count ? '動画を保存中…' : payload + ' / ' + sequence.count + ' 枚');
});
listen('busy', () => status('ウインドウを閉じるには、先に動画作成を中止してください。'));
window.__TAURI__.webview.getCurrentWebview().listen('tauri://drag-enter', () => $('folder').classList.add('over'));
window.__TAURI__.webview.getCurrentWebview().listen('tauri://drag-leave', () => $('folder').classList.remove('over'));
window.__TAURI__.webview.getCurrentWebview().listen('tauri://drag-drop', ({ payload }) => {
  $('folder').classList.remove('over');
  if (busy) return;
  if (payload.paths.length === 1) load(payload.paths[0]);
  else status('フォルダを1つ選択してください');
});
