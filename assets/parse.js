// Разбор ответов InnerTube (то, что music.youtube.com получает от своего сервера).
function textOf(col) {
  const runs = col && col.musicResponsiveListItemFlexColumnRenderer && col.musicResponsiveListItemFlexColumnRenderer.text && col.musicResponsiveListItemFlexColumnRenderer.text.runs;
  return Array.isArray(runs) ? runs.map(r => r.text || '').join('').trim() : '';
}
function secs(s) {
  if (!s) return 0;
  const p = String(s).trim().split(':').map(Number);
  return p.some(Number.isNaN) ? 0 : p.reduce((a, x) => a * 60 + x, 0);
}
function bigCover(u) { return u.replace(/=w\d+-h\d+/, '=w600-h600'); }
function trackFrom(r) {
  const play = r.overlay && r.overlay.musicItemThumbnailOverlayRenderer && r.overlay.musicItemThumbnailOverlayRenderer.content
    && r.overlay.musicItemThumbnailOverlayRenderer.content.musicPlayButtonRenderer;
  const id = (r.playlistItemData && r.playlistItemData.videoId)
    || (play && play.playNavigationEndpoint && play.playNavigationEndpoint.watchEndpoint && play.playNavigationEndpoint.watchEndpoint.videoId);
  const cols = r.flexColumns || [];
  // Недоступные треки (удалены, скрыты) приходят без videoId. YouTube Music показывает их серыми, мы тоже.
  if (!id && !textOf(cols[0])) return null;
  const thumbs = (r.thumbnail && r.thumbnail.musicThumbnailRenderer && r.thumbnail.musicThumbnailRenderer.thumbnail && r.thumbnail.musicThumbnailRenderer.thumbnail.thumbnails) || [];
  const cover = thumbs.length ? thumbs[thumbs.length - 1].url : '';
  const fixed = r.fixedColumns && r.fixedColumns[0] && r.fixedColumns[0].musicResponsiveListItemFixedColumnRenderer;
  const runs = fixed && fixed.text && fixed.text.runs;
  // В результатах поиска исполнитель, альбом и длительность лежат в одной строке.
  let artist = textOf(cols[1]), time = runs && runs[0] && runs[0].text;
  if (!fixed) {
    const parts = artist.split(' • ');
    if (/^\d+(:\d\d)+$/.test(parts[parts.length - 1])) { time = parts.pop(); artist = parts[0] || ''; }
  }
  let album = fixed ? textOf(cols[2]) : '';
  if (!fixed) { const p = textOf(cols[1]).split(' • '); if (p.length > 2) album = p[1]; }
  return {
    album,
    id: id || '',
    set: (r.playlistItemData && r.playlistItemData.playlistSetVideoId) || '',
    like: (JSON.stringify(r.menu || {}).match(/"likeStatus":"(\w+)"/) || [])[1] || '',
    title: textOf(cols[0]) || id,
    artist,
    cover,
    big: cover ? bigCover(cover) : '',
    mt: (JSON.stringify(r).match(/"musicVideoType":"(\w+)"/) || [])[1] || '',
    dur: secs(time),
    off: !id || r.musicItemRendererDisplayPolicy === 'MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT',
  };
}
function walk(n, f) {
  if (!n || typeof n !== 'object') return;
  if (Array.isArray(n)) { n.forEach(x => walk(x, f)); return; }
  if (n.musicResponsiveListItemRenderer) { f(n.musicResponsiveListItemRenderer); return; }
  for (const k in n) walk(n[k], f);
}
function parseTracks(root) {
  const out = [];
  walk(root, r => { const t = trackFrom(r); if (t) out.push(t); });
  return out;
}
// Сколько строк других типов (вдруг часть треков приходит в другом формате).
function countOther(root, into) {
  (function f(n) {
    if (!n || typeof n !== 'object') return;
    if (Array.isArray(n)) { n.forEach(f); return; }
    for (const k in n) {
      if (/ListItemRenderer$/.test(k) && k !== 'musicResponsiveListItemRenderer') into[k] = (into[k] || 0) + 1;
      f(n[k]);
    }
  })(root);
  return into;
}
// Общее число треков из заголовка плейлиста, например «701 песня».
function expectedCount(root) {
  const m = JSON.stringify(root).match(/"text":"(\d[\d\s,.\u00a0\u202f]*)\s*(?:songs?|tracks?|песен|песня|песни|трек\w*|пісен\w*|пісня|пісні|композиц\w*)/i);
  return m ? Number(m[1].replace(/\D/g, '')) : 0;
}
// Короткие тексты с цифрами вне списка треков (там может быть заявленное число, на любом языке).
function digitStrings(root) {
  const out = [];
  (function f(n) {
    if (!n || typeof n !== 'object' || out.length >= 12) return;
    if (Array.isArray(n)) { n.forEach(f); return; }
    if (n.musicResponsiveListItemRenderer) return;
    if (typeof n.text === 'string' && /\d/.test(n.text) && n.text.length < 60 && !out.includes(n.text)) out.push(n.text);
    for (const k in n) f(n[k]);
  })(root);
  return out;
}
function countRaw(root) {
  let n = 0;
  walk(root, () => { n++; });
  return n;
}
function nextToken(root) {
  let tok = null;
  (function f(n) {
    if (tok || !n || typeof n !== 'object') return;
    if (n.continuationCommand && n.continuationCommand.token) { tok = n.continuationCommand.token; return; }
    if (n.nextContinuationData && n.nextContinuationData.continuation) { tok = n.nextContinuationData.continuation; return; }
    for (const k in n) f(n[k]);
  })(root);
  return tok;
}
function findKey(n, key) {
  if (!n || typeof n !== 'object') return undefined;
  if (n[key] !== undefined) return n[key];
  for (const k in n) { const v = findKey(n[k], key); if (v !== undefined) return v; }
}
// Плитки библиотеки. Свой плейлист отличаем по пунктам меню «изменить/удалить».
function parsePlaylists(root) {
  const out = [];
  (function f(n) {
    if (!n || typeof n !== 'object') return;
    const r = n.musicTwoRowItemRenderer || n.musicResponsiveListItemRenderer;
    if (!r) { for (const k in n) f(n[k]); return; }
    for (const c of parseCards(n)) if (c.browse.startsWith('VL') && !/^VL(LM|SE)$/.test(c.browse))
      out.push({ ...c, own: /playlistEditorEndpoint|deletePlaylistEndpoint/.test(JSON.stringify(r.menu || {})) });
  })(root);
  return out;
}
// Очередь радио (ответ next).
function parsePanel(root) {
  const out = [], str = x => ((x && x.runs) || []).map(r => r.text).join('');
  (function f(n) {
    if (!n || typeof n !== 'object') return;
    if (n.playlistPanelVideoWrapperRenderer) return f(n.playlistPanelVideoWrapperRenderer.primaryRenderer);
    const r = n.playlistPanelVideoRenderer;
    if (!r) { for (const k in n) f(n[k]); return; }
    if (!r.videoId) return;
    const th = (r.thumbnail && r.thumbnail.thumbnails) || [], cover = th.length ? th[th.length - 1].url : '';
    const by = str(r.longBylineText).split(' • ');
    out.push({ id: r.videoId, title: str(r.title), artist: by[0] || '', album: by.length > 2 ? by[1] : '', dur: secs(str(r.lengthText)), cover, big: cover ? bigCover(cover) : '', like: '', off: false });
  })(root);
  return out;
}
// Артисты, плейлисты и альбомы: и строки поиска, и плитки на странице артиста.
function parseCards(root) {
  const out = [], seen = new Set();
  (function f(n) {
    if (!n || typeof n !== 'object') return;
    const r = n.musicResponsiveListItemRenderer || n.musicTwoRowItemRenderer;
    if (r) {
      const id = (r.navigationEndpoint && r.navigationEndpoint.browseEndpoint && r.navigationEndpoint.browseEndpoint.browseId) || '';
      if (/^(UC|VL|MPRE)/.test(id) && !seen.has(id)) {
        seen.add(id);
        const two = !!n.musicTwoRowItemRenderer, str = x => ((x && x.runs) || []).map(y => y.text).join('');
        const th = findKey(two ? r.thumbnailRenderer : r.thumbnail, 'thumbnails') || [];
        out.push({ browse: id, title: two ? str(r.title) : textOf(r.flexColumns[0]), artist: two ? str(r.subtitle) : textOf(r.flexColumns[1]),
          cover: th.length ? th[th.length - 1].url : '' });
      }
      return;
    }
    for (const k in n) f(n[k]);
  })(root);
  return out;
}
// Полки на странице артиста: альбомы, синглы, плейлисты, похожие.
function artistShelves(root) {
  const out = [];
  (function f(n) {
    if (!n || typeof n !== 'object') return;
    const c = n.musicCarouselShelfRenderer;
    if (!c) { for (const k in n) f(n[k]); return; }
    const head = (c.header && c.header.musicCarouselShelfBasicHeaderRenderer) || {};
    const title = ((head.title && head.title.runs) || []).map(r => r.text).join('');
    const cards = parseCards(c.contents);
    if (!cards.length) return;
    const id = cards[0].browse;
    const group = id.startsWith('MPRE') ? (/single|сингл/i.test(title) ? 'singles' : 'albums') : id.startsWith('VL') ? 'playlists' : 'related';
    out.push({ group, cards, more: findKey(head.moreContentButton, 'browseEndpoint') });
  })(root);
  return out;
}
function pageHead(root) {
  const h = findKey(root, 'musicImmersiveHeaderRenderer') || findKey(root, 'musicResponsiveHeaderRenderer')
    || findKey(root, 'musicDetailHeaderRenderer') || findKey(root, 'musicVisualHeaderRenderer') || {};
  const th = findKey(h.thumbnail, 'thumbnails') || [];
  const str = x => ((x && x.runs) || []).map(y => y.text).join('');
  const sub = findKey(h.subscriptionButton, 'subscriberCountText');
  return { title: str(h.title), by: str(h.straplineTextOne), cover: th.length ? bigCover(th[th.length - 1].url) : '',
    banner: th.length ? th[th.length - 1].url : '', subs: str(h.monthlyListenerCount) || str(sub), about: str(h.description) };
}
function lyricsId(root) { return (JSON.stringify(root).match(/"browseId":"(MPLY[\w-]+)"/) || [])[1] || ''; }
function timedLines(root) {
  const d = findKey(root, 'timedLyricsData');
  if (!Array.isArray(d)) return null;
  // Строки без времени пропускаем: с нулём вместо времени подсветка прыгает в конец.
  const out = d.filter(x => x.cueRange && x.cueRange.startTimeMilliseconds !== undefined).map(x => ({
    t: Number(x.cueRange.startTimeMilliseconds) / 1000, end: Number(x.cueRange.endTimeMilliseconds || 0) / 1000, text: x.lyricLine || '' }));
  return goodTimes(out) ? out : null;
}
// Настоящие тайминги идут по возрастанию и почти не повторяются.
function goodTimes(l) {
  return l.length > 1 && l.every((x, i) => Number.isFinite(x.t) && (!i || x.t >= l[i - 1].t)) && new Set(l.map(x => x.t)).size > l.length / 2;
}
function plainLyrics(root) {
  const s = findKey(root, 'musicDescriptionShelfRenderer');
  return ((s && s.description && s.description.runs) || []).map(r => r.text || '').join('');
}
if (typeof module !== 'undefined') module.exports = { parsePlaylists, parsePanel, artistShelves, parseCards, pageHead, lyricsId, timedLines, plainLyrics, parseTracks, nextToken, secs, countOther, expectedCount, countRaw, digitStrings };
