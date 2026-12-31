const {parseTracks,nextToken,secs,countOther,expectedCount}=require(require('path').join(__dirname,'../assets/parse.js'));
const assert=require('assert');
const item=(id,t,a,d,off)=>({musicResponsiveListItemRenderer:{playlistItemData:{videoId:id},
 thumbnail:{musicThumbnailRenderer:{thumbnail:{thumbnails:[{url:'https://lh3.googleusercontent.com/x=w60-h60-l90-rj'},{url:'https://lh3.googleusercontent.com/x=w120-h120-l90-rj'}]}}},
 flexColumns:[{musicResponsiveListItemFlexColumnRenderer:{text:{runs:[{text:t}]}}},{musicResponsiveListItemFlexColumnRenderer:{text:{runs:[{text:a},{text:' & '},{text:'B'}]}}}],
 fixedColumns:[{musicResponsiveListItemFixedColumnRenderer:{text:{runs:[{text:d}]}}}],
 ...(off?{musicItemRendererDisplayPolicy:'MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT'}:{})}});
const page={contents:{twoColumnBrowseResultsRenderer:{secondaryContents:{sectionListRenderer:{contents:[{musicPlaylistShelfRenderer:{contents:[
 item('a1','Песня','Артист','3:05'),item('a2','Другая','X','1:02:03',true),{musicResponsiveListItemRenderer:{flexColumns:[]}},
 {continuationItemRenderer:{continuationEndpoint:{continuationCommand:{token:'TOK'}}}}]}}]}}}}};
const t=parseTracks(page);
assert.equal(t.length,2); assert.deepEqual(t.map(x=>x.id),['a1','a2']);
assert.equal(t[0].title,'Песня'); assert.equal(t[0].artist,'Артист & B'); assert.equal(t[0].dur,185); assert.equal(t[1].dur,3723);
assert.equal(t[0].cover.includes('w120-h120'),true); assert.equal(t[0].big,'https://lh3.googleusercontent.com/x=w600-h600-l90-rj');
assert.equal(t[0].off,false); assert.equal(t[1].off,true);
assert.equal(nextToken(page),'TOK'); assert.equal(nextToken({a:{b:1}}),null);
assert.equal(secs('bad'),0);
const gone={musicResponsiveListItemRenderer:{flexColumns:[{musicResponsiveListItemFlexColumnRenderer:{text:{runs:[{text:'Удалён'}]}}}]}};
const g=parseTracks({x:[gone]}); assert.equal(g.length,1); assert.equal(g[0].id,''); assert.equal(g[0].off,true);
assert.deepEqual(countOther({a:[{musicMultiRowListItemRenderer:{}},{musicMultiRowListItemRenderer:{}}],musicResponsiveListItemRenderer:{}},{}),{musicMultiRowListItemRenderer:2});
assert.equal(expectedCount({s:{runs:[{text:'Плейлист'},{text:'701 песня'}]}}),701);
assert.equal(expectedCount({runs:[{text:'1,234 songs'}]}),1234); assert.equal(expectedCount({a:1}),0);
console.log('parse OK');
const {countRaw}=require(require('path').join(__dirname,'../assets/parse.js'));
assert.equal(countRaw({a:[{musicResponsiveListItemRenderer:{}},{b:{musicResponsiveListItemRenderer:{}}}]}),2); console.log('countRaw OK');
const {digitStrings}=require(require('path').join(__dirname,'../assets/parse.js'));
assert.deepEqual(digitStrings([{h:{runs:[{text:'701 пісня'},{text:'abc'}]}},{musicResponsiveListItemRenderer:{x:{text:'9'}}}]),['701 пісня']);
assert.equal(expectedCount({runs:[{text:'701 пісень'}]}),701); assert.equal(expectedCount({runs:[{text:'701 композиция'}]}),701);
console.log('digits OK');
const {lyricsId,timedLines,plainLyrics}=require(require('path').join(__dirname,'../assets/parse.js'));
const col=s=>({musicResponsiveListItemFlexColumnRenderer:{text:{runs:[{text:s}]}}});
const [f]=parseTracks({x:[{musicResponsiveListItemRenderer:{playlistItemData:{videoId:'s1'},flexColumns:[col('S'),col('Art • Album • 2:05')],menu:{menuRenderer:{topLevelButtons:[{likeButtonRenderer:{likeStatus:'DISLIKE'}}]}}}}]});
assert.equal(f.artist,'Art'); assert.equal(f.dur,125); assert.equal(f.like,'DISLIKE');
assert.equal(lyricsId({a:{browseId:'MPLYt_abc-1'}}),'MPLYt_abc-1');
assert.equal(timedLines({a:{timedLyricsData:[{lyricLine:'la',cueRange:{startTimeMilliseconds:'1500'}},{lyricLine:'lo',cueRange:{startTimeMilliseconds:'2500'}}]}})[1].t,2.5);
assert.equal(plainLyrics({c:[{musicDescriptionShelfRenderer:{description:{runs:[{text:'a\nb'}]}}}]}),'a\nb');
console.log('search+lyrics OK');
const tl=a=>timedLines({timedLyricsData:a}), ln=(ms)=>({lyricLine:'x',cueRange:{startTimeMilliseconds:ms}});
assert.equal(tl([ln('0'),ln('0'),ln('0')]),null); assert.equal(tl([{lyricLine:'a'},{lyricLine:'b'}]),null);
assert.equal(tl([ln('1000'),{lyricLine:'gap'},ln('3000')]).length,2); console.log('timings OK');
const {parseCards}=require(require('path').join(__dirname,'../assets/parse.js'));
assert.deepEqual(parseCards({a:[{musicTwoRowItemRenderer:{title:{runs:[{text:'Alb'}]},navigationEndpoint:{browseEndpoint:{browseId:'MPREb_1'}}}}]}),[{browse:'MPREb_1',title:'Alb',artist:'',cover:''}]);
console.log('cards OK');
const {artistShelves}=require(require('path').join(__dirname,'../assets/parse.js'));
const shelf=(t,id)=>({musicCarouselShelfRenderer:{header:{musicCarouselShelfBasicHeaderRenderer:{title:{runs:[{text:t}]}}},contents:[{musicTwoRowItemRenderer:{title:{runs:[{text:'x'}]},navigationEndpoint:{browseEndpoint:{browseId:id}}}}]}});
assert.deepEqual(artistShelves([shelf('Альбомы','MPRE1'),shelf('Синглы и EP','MPRE2'),shelf('Плейлисты','VL1')]).map(x=>x.group),['albums','singles','playlists']);
console.log('shelves OK');
