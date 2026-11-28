// 抽取器自测：用真实抓取的 wikitext 片段
const { extract } = require('./pcgw-extract');

const aeterna = `{{Infobox game
|cover        = Aeterna Noctis cover.png
|developers   =
{{Infobox game/row/developer|Summit Vertex Studio}}
|publishers   =
|engines      =
|steam appid  = 1517970
|steam appid side  =
|gogcom id    =
|license      = commercial
}}

==Game data==
===Configuration file(s) location===
{{Game data|
{{Game data/config|Windows|HKEY_CURRENT_USER\\Software\\AeternaTheGame\\Aeterna Noctis}}
}}

===Save game data location===
{{Game data|
{{Game data/saves|Windows|{{p|userprofile\\appdata\\locallow}}\\AeternaTheGame\\Aeterna Noctis}}
}}
`;

const cp2077 = `{{Infobox game
|steam appid  = 1091500
|gogcom id    = 2093619782 <!-- the main store "package" depot, but not the game -->
}}

==Availability==
{{Availability|
{{Availability/row| Steam | https://store.steampowered.com/app/1091500 | Steam |  | Windows, OS X }}
{{Availability/row| Epic Games Store | 135f0ff8 | EGS |  | Windows }}
{{Availability/row| GOG.com | cyberpunk_2077 | DRM-free | Version | Windows, OS X }}
{{Availability/row| itch.io | https://cp2077.itch.io | DRM-free | | Windows }}
}}

==Game data==
===Configuration file(s) location===
{{Game data|
{{Game data/config|Windows|{{P|localappdata}}\\CD Projekt Red\\Cyberpunk 2077}}
{{Game data/config|OS X|{{P|osxhome}}/Library/Application Support/CD Projekt Red/Cyberpunk 2077}}
}}

===Save game data location===
{{Game data|
{{Game data/saves|Windows|{{p|userprofile}}\\Saved Games\\CD Projekt Red\\Cyberpunk 2077}}
{{Game data/saves|OS X|{{P|osxhome}}/Library/Application Support/CD Projekt Red/Cyberpunk 2077/saves}}
}}
{{--}} Does not respect a relocated folder.
`;

for (const [name, wt] of [['aeterna', aeterna], ['cp2077', cp2077]]) {
  const rec = extract(0, name, wt);
  console.log('=== ' + name + ' ===');
  console.log(JSON.stringify(rec, null, 1));
}

// 断言
const a = extract(0, 'a', aeterna);
console.assert(a.steamAppid === '1517970', 'aeterna steam id');
console.assert(a.rows.length === 2, 'aeterna 2 rows');
console.assert(a.rows[0].registry === true && a.rows[0].kind === 'config', 'aeterna reg row');
console.assert(a.rows[1].path.includes('{{p|userprofile\\appdata\\locallow}}'), 'aeterna placeholder verbatim');

const c = extract(0, 'c', cp2077);
console.assert(c.gogcomId.includes('2093619782') && c.gogcomId.includes('<!--'), 'gog comment kept');
console.assert(JSON.stringify(c.stores) === JSON.stringify(['Steam', 'Epic', 'GOG']), 'stores filtered: ' + JSON.stringify(c.stores));
console.assert(c.rows.length === 4, 'cp 4 rows');
console.assert(c.rows[2].os === 'win' && c.rows[2].kind === 'saves', 'cp saves row');
const assert = require('node:assert/strict');
const { pendingPages } = require('./incremental-sync.cjs');
const { buildSaveLocation } = require('./sync-pcgamingwiki.js');
const referenced = extract(1, 'Footnote fixture', String.raw`
{{Game data/saves|Windows|{{p|appdata}}\Example\save<ref name="a" />|{{p|appdata}}\Example\slot<ref>Version A | Example</ref>|<ref>Only a note</ref>}}
`);
assert.deepEqual(referenced.rows.map(row => row.path), [
  '{{p|appdata}}\\Example\\save', '{{p|appdata}}\\Example\\slot',
]);
const withNestedNote = extract(2, 'Nested note fixture', String.raw`
{{Game data/saves|Windows|{{p|game}}\Saves\slot.sav{{Note|Also see {{Folder|{{p|game}}\Other}}.}}<!-- old layout -->}}
`);
assert.deepEqual(withNestedNote.rows.map(row => row.path), ['{{p|game}}\\Saves\\slot.sav']);
const oldEdition = extract(3, 'Older edition fixture', String.raw`
{{Game data/config|Microsoft Store|{{p|localappdata}}\Game\options.txt ''(Old Preview)''{{note|Moved in 1.21}}}}
`);
assert.deepEqual(oldEdition.rows.map(row => row.path), ['{{p|localappdata}}\\Game\\options.txt']);
const named = extract(4, 'Named argument fixture', String.raw`
{{Game data/saves|Windows|{{p|game}}\Save\slot=1.sav|ref=<ref>Source</ref>|notes=Game note|2={{p|appdata}}\Example\options.ini}}
`);
assert.deepEqual(named.rows.map(row => row.path), [
  '{{p|game}}\\Save\\slot=1.sav', '{{p|appdata}}\\Example\\options.ini',
]);
const changes = new Map([[1, 11], [2, 21], [3, 31], [4, 41], [5, 51]]);
const cache = new Map([[1, { revid: 10, wikitext: 'previous' }], [2, { revid: 21, wikitext: 'current' }],
  [3, { revid: 32, wikitext: 'newer' }], [4, { pageid: 4 }], [5, { revid: 51 }]]);
assert.deepEqual(pendingPages(changes, cache), [1, 4, 5]);
const paths = buildSaveLocation(extract(88289, 'A2 Racer IV', String.raw`
{{Game data/config|Windows|{{p|game}}}}
{{Game data/saves|Windows|{{p|game}}\SaveGame0.RCR}}
`).rows);
assert.deepEqual(paths.win, ['{{p|game}}', '{{p|game}}\\SaveGame0.RCR']);
assert.deepEqual(paths.win_kinds, ['config', 'saves']);
const appData = extract(219040, 'Project P.I.T.T.', String.raw`
{{Game data/saves|Windows|%APPDATA%\Godot\app_userdata\Project P.I.T.T}}
{{Game data/saves|macOS|~/Library/Application Support/Godot/app_userdata/Project P.I.T.T}}
{{Game data/saves|Linux|~/.local/share/godot/app_userdata/Project P.I.T.T}}
`);
assert.deepEqual(appData.rows.map(row => row.path), [
  '{{p|appdata}}\\Godot\\app_userdata\\Project P.I.T.T',
  '{{p|osxhome}}/Library/Application Support/Godot/app_userdata/Project P.I.T.T',
  '{{p|linuxhome}}/.local/share/godot/app_userdata/Project P.I.T.T',
]);
const { observeSavePaths } = require('./sync-pcgamingwiki');
function observe(text) {
  return observeSavePaths({ ...extract(42, 'Game', text), revid: 100, wikitext: text });
}
assert.equal(observe('#REDIRECT [[New page]]'), null);
assert.equal(observe('No game record'), null);
assert.deepEqual(JSON.parse(observe('{{Infobox game|test}}').save_location).win, []);
const latest = observe(String.raw`
{{Infobox game|test}}
{{Game data/saves|Windows|{{p|appdata}}\..\LocalLow\Maker\Game}}
{{Game data/saves|Windows|{{p|userprofile/appdata/locallow}}\Maker\Game\slot.sav}}
{{Game data/config|Windows|{{p|game}}}}
`);
assert.deepEqual(JSON.parse(latest.save_location).win, [
  '{{p|userprofile\\appdata\\locallow}}\\Maker\\Game',
  '{{p|userprofile\\appdata\\locallow}}\\Maker\\Game\\slot.sav',
]);
assert.deepEqual(JSON.parse(latest.unresolved_buckets), ['win']);
const floppyTitle = observe(String.raw`
{{Infobox game|test}}
{{Game data/saves|PC booter|A:\|B:\}}
{{Game data/saves|DOS|{{p|game}}\disks\slot.sav}}
`);
assert.deepEqual(JSON.parse(floppyTitle.save_location).win, ['{{p|game}}\\disks\\slot.sav']);
assert.deepEqual(JSON.parse(floppyTitle.unresolved_buckets), []);
assert.deepEqual(buildSaveLocation([{ os: null, path: 'A:\\', kind: 'saves' }]).win, []);
const retroArchText = String.raw`{{Game data/config|Windows|{{p|game}}\config\<core name>\*.opt}}`;
const retroArch = observeSavePaths({ ...extract(141560, 'RetroArch', retroArchText), revid: 1, wikitext: retroArchText });
assert.deepEqual(JSON.parse(retroArch.save_location).win, ['{{p|game}}\\config\\*\\*.opt']);
assert.deepEqual(JSON.parse(retroArch.save_location).win_kinds, ['config']);
assert.deepEqual(JSON.parse(retroArch.unresolved_buckets), []);
const { splitTopLevel } = require('./pcgw-extract');
assert.ok(extract(42, 'Registry alias', '{{Game data/config|Windows|{{registry|{{path| hkcu }}\\Software\\Test}}}}').rows[0].registry);
assert.deepEqual(splitTopLevel('one<!--a|b-->|<NoWiki>a|b</NoWiki>|three'),
  ['one<!--a|b-->', '<NoWiki>a|b</NoWiki>', 'three']);
const wrapped = extract(42, 'Wrapped paths', String.raw`
{{Game data/config|Windows|{{file|{{p|game}}\prefs.ini}}|{{registry|HKEY_CURRENT_USER\Software\Test}}}}
{{Game data/saves|Windows|{{folder|{{p|appdata}}\Test\Save}}|<nowiki>*</nowiki>.sav}}
`);
assert.deepEqual(wrapped.rows.map(row => [row.path, row.registry]), [
  ['{{p|game}}\\prefs.ini', false], ['HKEY_CURRENT_USER\\Software\\Test', true],
  ['{{p|appdata}}\\Test\\Save', false], ['<nowiki>*</nowiki>.sav', false],
]);
console.log('ALL ASSERTIONS PASSED');
