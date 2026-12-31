// Работает внутри скрытого окна с music.youtube.com: вход, лайки и звук.
(() => {
  if (window.top !== window) return;
  if (location.hostname !== 'music.youtube.com' && location.hostname !== '127.0.0.1') return;
  /*PARSE*/
  const send = o => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (_) {} };
  const cfg = k => { try { return window.ytcfg && window.ytcfg.get(k); } catch (_) { return undefined; } };
  const cookie = n => { const m = document.cookie.match(new RegExp('(?:^|;\\s*)' + n + '=([^;]+)')); return m && m[1]; };
  const video = () => document.querySelector('video');
  const mp = () => document.getElementById('movie_player');

  async function sapisidHash() {
    const sid = cookie('SAPISID') || cookie('__Secure-3PAPISID');
    if (!sid || !(window.crypto && crypto.subtle)) return null;
    const ts = Math.floor(Date.now() / 1000);
    const buf = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(ts + ' ' + sid + ' ' + location.origin));
    const hex = Array.from(new Uint8Array(buf)).map(b => b.toString(16).padStart(2, '0')).join('');
    return 'SAPISIDHASH ' + ts + '_' + hex;
  }
  async function post(endpoint, body) {
    const key = cfg('INNERTUBE_API_KEY');
    const headers = {
      'Content-Type': 'application/json',
      'X-Goog-AuthUser': '0',
      'X-Origin': location.origin,
      'X-YouTube-Client-Name': String(cfg('INNERTUBE_CONTEXT_CLIENT_NAME') || 67),
      'X-YouTube-Client-Version': String(cfg('INNERTUBE_CONTEXT_CLIENT_VERSION') || ''),
    };
    const auth = await sapisidHash();
    if (auth) headers.Authorization = auth;
    const r = await fetch('/youtubei/v1/' + endpoint + '?prettyPrint=false' + (key ? '&key=' + key : ''),
      { method: 'POST', headers, body: JSON.stringify(body), credentials: 'include' });
    if (!r.ok) throw new Error('YouTube ответил ' + r.status);
    return r.json();
  }
  let busy = false;
  // Читает весь плейлист постранично. Возвращает треки и сведения о ходе загрузки.
  async function fetchAll(browseId, context, maxPages, onPage) {
    let body = { context, browseId };
    const count = new Map(), tracks = [], perPage = [], other = {};
    let last, pages = 0, rows = 0, expected = 0, noId = 0, dupes = 0, nums = [], stop = 'нет продолжения';
    while (pages < maxPages) {
      last = await post('browse', body);
      pages++;
      if (!expected) expected = expectedCount(last);
      if (pages === 1) nums = digitStrings(last);
      countOther(last, other);
      const part = parseTracks(last), raw = countRaw(last);
      rows += part.length;
      for (const t of part) {
        const n = (count.get(t.id || 'off') || 0) + 1;
        count.set(t.id || 'off', n);
        if (!t.id) noId++; else if (n > 1) dupes++;
        t.key = t.id ? (n > 1 ? t.id + '#' + n : t.id) : 'off#' + noId;
        tracks.push(t);
      }
      onPage(tracks.length);
      const tok = nextToken(last);
      perPage.push(raw + '/' + part.length + (tok ? '→' : '■'));
      if (!tok) break;
      if (!part.length && pages > 1) { stop = 'страница без треков'; break; }
      body = { context, continuation: tok };
    }
    if (pages >= maxPages) stop = 'лимит страниц';
    return { tracks, last, stats: { pages, rows, expected, noId, dupes, other, stop, perPage, nums, keys: Object.keys(last || {}).join(',') } };
  }
  async function library() {
    if (busy) return;
    busy = true;
    try {
      const context = cfg('INNERTUBE_CONTEXT');
      if (!context) throw new Error('Страница YouTube Music ещё не готова, повторите через пару секунд');
      const main = await fetchAll('VLLM', context, 300, n => send({ t: 'progress', n }));
      if (!main.tracks.length) throw new Error('Не нашёл треков в ответе (поля: ' + Object.keys(main.last || {}).join(',') + ')');
      send({ t: 'library', tracks: main.tracks, stats: main.stats });
    } catch (e) {
      send({ t: 'error', msg: String(e && e.message || e) });
    } finally { busy = false; }
  }

  // Конец трека ловим сами и чуть раньше сайта, иначе он включает свой следующий трек.
  let want = '', real = '', prev = '', armed = false, fired = false, since = 0;
  const isAd = () => { const p = mp(); return !!(p && p.classList && p.classList.contains('ad-showing')); };
  const curId = () => { try { return mp().getVideoData().video_id || ''; } catch (_) { return ''; } };
  function finish() {
    if (fired || !want) return;
    fired = true;
    const p = mp();
    if (p && p.pauseVideo) p.pauseVideo(); else if (video()) video().pause();
    send({ t: 'ended', id: want });
  }
  // Время берём у плеера сайта: у <video> при склейке треков оно может быть общим.
  function times() {
    const v = video();
    let pos = v ? v.currentTime : 0, dur = v ? v.duration : 0;
    try { const d = mp().getDuration(); if (d > 0) { dur = d; pos = mp().getCurrentTime(); } } catch (_) {}
    return [pos || 0, isFinite(dur) ? dur : 0];
  }
  function watch() {
    if (!want || fired || isAd()) return;
    const id = curId(), [pos, dur] = times();
    if (id && id !== real) {
      if (armed) return finish(); // сайт сам переключился дальше
      if (Date.now() - since < 5000 || id === prev) return;
      real = id; // сайт подменил запрошенный ролик его другой версией
    }
    let state;
    try { state = mp().getPlayerState(); } catch (_) {}
    if (dur - pos > 1 && pos > 0) armed = true;
    if (armed && (dur - pos <= 0.6 || state === 0)) finish();
  }
  setInterval(watch, 250);
  document.addEventListener('timeupdate', watch, true);
  document.addEventListener('ended', e => {
    if (e.target && e.target.tagName === 'VIDEO' && !isAd() && (armed || Date.now() - since > 5000)) finish();
  }, true);

  const FILTERS = {
    songs: 'EgWKAQIIAWoMEA4QChADEAQQCRAF',
    videos: 'EgWKAQIQAWoMEA4QChADEAQQCRAF',
    artists: 'EgWKAQIgAWoMEA4QChADEAQQCRAF',
    playlists: 'Eg-KAQwIABAAGAAgACgBMABqChAEEAMQCRAFEAo%3D',
  };
  async function search(q, seq, kind) {
    try {
      const r = await post('search', { context: cfg('INNERTUBE_CONTEXT'), query: q, params: FILTERS[kind] });
      send({ t: 'results', seq, items: kind === 'songs' || kind === 'videos' ? parseTracks(r).filter(t => t.id) : parseCards(r) });
    } catch (e) { send({ t: 'results', seq, items: [], error: String(e.message || e) }); }
  }
  // Страница артиста, плейлиста или альбома.
  async function browse(id, seq) {
    try {
      const context = cfg('INNERTUBE_CONTEXT');
      const main = await fetchAll(id, context, 20, () => {});
      const head = pageHead(main.last && main.stats.pages === 1 ? main.last : await post('browse', { context, browseId: id }));
      let tracks = main.tracks.filter(t => t.id), cards = [];
      if (id.startsWith('UC')) {
        for (const shelf of artistShelves(main.last)) {
          let list = shelf.cards;
          if (shelf.more) try { // полный список за кнопкой «Ещё»
            const full = parseCards(await post('browse', { context, browseId: shelf.more.browseId, params: shelf.more.params }));
            if (full.length > list.length) list = full;
          } catch (_) {}
          cards.push(...list.map(c => ({ ...c, group: shelf.group })));
        }
        // На странице артиста только несколько песен, полный список лежит отдельным плейлистом.
        const all = (JSON.stringify(findKey(main.last, 'musicShelfRenderer') || {}).match(/"browseId":"(VL[\w-]+)"/) || [])[1];
        if (all) { const more = (await fetchAll(all, context, 3, () => {})).tracks.filter(t => t.id); if (more.length) tracks = more; }
      }
      for (const t of tracks) {
        t.key = t.id;
        if (!t.artist) t.artist = head.by || head.title;
        if (!t.cover) { t.cover = head.cover; t.big = head.cover; }
      }
      send({ t: 'page', seq, head, id, title: head.title, artist: id.startsWith('UC'), tracks, cards });
    } catch (e) { send({ t: 'page', seq, title: '', tracks: [], cards: [], error: String(e.message || e) }); }
  }
  // Свои и сохранённые плейлисты из библиотеки.
  async function playlists() {
    try {
      const context = cfg('INNERTUBE_CONTEXT');
      let body = { context, browseId: 'FEmusic_liked_playlists' };
      const items = new Map();
      for (let i = 0; i < 20; i++) {
        const r = await post('browse', body);
        for (const p of parsePlaylists(r)) items.set(p.browse, p);
        const tok = nextToken(r);
        if (!tok) break;
        body = { context, continuation: tok };
      }
      send({ t: 'playlists', items: [...items.values()] });
    } catch (e) { send({ t: 'playlists', items: [], error: String(e.message || e) }); }
  }
  // Моя волна: радио YouTube Music от нескольких треков.
  async function wave(seeds, seq) {
    const found = new Map();
    let error = '';
    const one = async id => {
      try {
        const r = await post('next', { context: cfg('INNERTUBE_CONTEXT'), videoId: id, playlistId: 'RDAMVM' + id, isAudioOnly: true });
        for (const t of parsePanel(r)) if (t.id !== id) {
          const old = found.get(t.id);
          // hits: скольким вашим трекам эта песня оказалась похожей.
          if (old) old.hits++; else found.set(t.id, { ...t, hits: 1 });
        }
      } catch (e) { error = String(e.message || e); }
    };
    for (let i = 0; i < seeds.length; i += 4) await Promise.all(seeds.slice(i, i + 4).map(one));
    send({ t: 'wave', seq, tracks: [...found.values()], error });
  }
  // Действия с плейлистами.
  async function act(a) {
    try {
      const context = cfg('INNERTUBE_CONTEXT'), playlistId = String(a.playlist || '').replace(/^VL/, '');
      const edit = async action => {
        const r = await post('browse/edit_playlist', { context, playlistId, actions: [action] });
        if (r.status !== 'STATUS_SUCCEEDED') throw new Error('YouTube отклонил изменение');
      };
      if (a.op === 'create') {
        const r = await post('playlist/create', { context, title: a.title, privacyStatus: 'PRIVATE', videoIds: a.video ? [a.video] : [] });
        if (!r.playlistId) throw new Error('Плейлист не создан');
      } else if (a.op === 'delete') await post('playlist/delete', { context, playlistId });
      else if (a.op === 'rename') await edit({ action: 'ACTION_SET_PLAYLIST_NAME', playlistName: a.title });
      else if (a.op === 'add') await edit({ action: 'ACTION_ADD_VIDEO', addedVideoId: a.video });
      else if (a.op === 'remove') await edit({ action: 'ACTION_REMOVE_VIDEO', removedVideoId: a.video, setVideoId: a.set });
      else await post(a.op === 'save' ? 'like/like' : 'like/removelike', { context, target: { playlistId } });
      send({ t: 'done', req: a.req, ok: true });
    } catch (e) { send({ t: 'done', req: a.req, ok: false, error: String(e.message || e) }); }
  }
  // Дата выхода: точная из описания, иначе год из очереди YouTube Music.
  async function released(id) {
    const context = cfg('INNERTUBE_CONTEXT');
    let date = '', year = '';
    try {
      const r = await post('player', { context, videoId: id });
      const d = ((r.videoDetails && r.videoDetails.shortDescription) || '').match(/Released on: (\d{4})-(\d\d)-(\d\d)/);
      if (d) date = d[3] + '.' + d[2] + '.' + d[1];
    } catch (_) {}
    if (!date) try {
      const r = await post('next', { context, videoId: id, isAudioOnly: true });
      const find = n => {
        if (!n || typeof n !== 'object' || year) return;
        const v = n.playlistPanelVideoRenderer;
        if (v && v.videoId === id) { const m = ((v.longBylineText && v.longBylineText.runs) || []).map(x => x.text).join('').match(/• ((19|20)\d\d)$/); if (m) year = m[1]; return; }
        for (const k in n) find(n[k]);
      };
      find(r);
    } catch (_) {}
    send({ t: 'released', id, text: date || year });
  }
  async function rate(id, status) {
    const path = { LIKE: 'like/like', DISLIKE: 'like/dislike', INDIFFERENT: 'like/removelike' }[status];
    try {
      await post(path, { context: cfg('INNERTUBE_CONTEXT'), target: { videoId: id } });
      send({ t: 'rated', id, status, ok: true });
    } catch (e) { send({ t: 'rated', id, status, ok: false, error: String(e.message || e) }); }
  }
  // Запасной источник текста: сам YouTube Music.
  async function lyrics(id) {
    let synced = null, plain = '';
    try {
      const context = cfg('INNERTUBE_CONTEXT');
      const browseId = lyricsId(await post('next', { context, videoId: id }));
      if (browseId) {
        try {
          // Тайминги строк отдаются только мобильному клиенту.
          const r = await fetch('/youtubei/v1/browse?prettyPrint=false', {
            method: 'POST', credentials: 'omit', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ browseId, context: { client: { clientName: 'ANDROID_MUSIC', clientVersion: '7.21.50' } } }),
          });
          synced = timedLines(await r.json());
        } catch (_) {}
        if (!synced) plain = plainLyrics(await post('browse', { context, browseId }));
      }
    } catch (_) {}
    send({ t: 'lyrics', id, synced, plain });
  }

  // Эквалайзер: звук <video> пропускаем через фильтры Web Audio.
  const BANDS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
  const sources = new WeakMap();
  let ac, pre, bands, eqSet = { on: false, pre: 0, gains: [] };
  function applyEq() {
    const v = video();
    if (!v || (!ac && !eqSet.on)) return;
    try {
      if (!ac) {
        ac = new AudioContext();
        pre = ac.createGain();
        bands = BANDS.map((freq, i) => {
          const f = ac.createBiquadFilter();
          f.type = i === 0 ? 'lowshelf' : i === BANDS.length - 1 ? 'highshelf' : 'peaking';
          f.frequency.value = freq; f.Q.value = 1.1;
          return f;
        });
        bands.reduce((a, b) => (a.connect(b), b), pre).connect(ac.destination);
      }
      if (ac.state !== 'running') { ac.resume(); return; } // не уводим звук в спящий контекст
      if (!sources.has(v)) { const s = ac.createMediaElementSource(v); s.connect(pre); sources.set(v, s); }
      pre.gain.value = eqSet.on ? Math.pow(10, eqSet.pre / 20) : 1;
      bands.forEach((f, i) => { f.gain.value = eqSet.on ? eqSet.gains[i] || 0 : 0; });
    } catch (_) {}
  }

  let lastAuth, tinyFor = '';
  function reportAuth() {
    if (!cfg('INNERTUBE_API_KEY')) return;
    const v = cfg('LOGGED_IN') === true;
    if (v !== lastAuth) { lastAuth = v; send({ t: 'auth', loggedIn: v }); }
  }
  function reportState() {
    const v = video();
    if (!v) return;
    const p = mp();
    let id = '';
    try { id = (p && p.getVideoData && p.getVideoData().video_id) || ''; } catch (_) {}
    watch();
    // Картинку никто не видит: берём самое низкое качество видео, чтобы не грузить процессор.
    // Только один раз на ролик: у видео повторная смена качества перезапускает поток с нуля.
    try { if (id && id !== tinyFor) { tinyFor = id; p.setPlaybackQualityRange('tiny', 'tiny'); } } catch (_) {}
    applyEq();
    const [pos, dur] = times();
    send({ t: 'state', ad: isAd(), id, pos, dur, paused: v.paused });
  }
  setInterval(reportAuth, 500);
  setInterval(reportState, 400);
  // Сайт иногда спрашивает «Вы ещё слушаете?» и ставит паузу.
  setInterval(() => {
    const b = document.querySelector('ytmusic-you-there-renderer button');
    if (b) b.click();
  }, 5000);

  // Год выхода: из описания ролика («℗ 2019»), иначе из даты публикации.
  const yearQueue = [];
  let yearJobs = 0;
  async function yearWorker() {
    yearJobs++;
    while (yearQueue.length) {
      const id = yearQueue.pop(); // свежие запросы (видимые строки) первыми
      try {
        const r = await post('player', { context: cfg('INNERTUBE_CONTEXT'), videoId: id });
        const m = (r.microformat && r.microformat.microformatDataRenderer) || {};
        const d = ((r.videoDetails && r.videoDetails.shortDescription) || '') + '\n' + (m.description || '');
        const hit = d.match(/(?:℗|Released on:)\s*((?:19|20)\d\d)/);
        send({ t: 'year', id, y: hit ? hit[1] : String(m.publishDate || m.uploadDate || '').slice(0, 4) });
      } catch (_) {}
    }
    yearJobs--;
  }
  window.__val = {
    years(ids) { yearQueue.push(...ids); while (yearJobs < 3 && yearQueue.length) yearWorker(); },
    hello() { lastAuth = undefined; send({ t: 'engine', host: location.hostname }); reportAuth(); },
    eq(x) { eqSet = x; applyEq(); },
    library, search, browse, rate, lyrics, released, act, playlists, wave,
    play(id) {
      prev = curId(); want = real = id; armed = fired = false; since = Date.now();
      const p = mp();
      if (p && p.loadVideoById) p.loadVideoById(id);
      else location.href = 'https://music.youtube.com/watch?v=' + encodeURIComponent(id);
    },
    pause() { const p = mp(); if (p && p.pauseVideo) p.pauseVideo(); else if (video()) video().pause(); },
    resume() { const p = mp(); if (p && p.playVideo) p.playVideo(); else if (video()) video().play(); },
    seek(t) { const p = mp(); if (p && p.seekTo) p.seekTo(t, true); else if (video()) video().currentTime = t; },
    volume(x) {
      const p = mp();
      if (p && p.setVolume) p.setVolume(Math.round(x * 100));
      if (video()) video().volume = x;
    },
  };
  send({ t: 'engine', host: location.hostname });
})();
