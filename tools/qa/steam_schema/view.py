"""Human-facing, self-contained rendering of the Steam Input audit."""

import json

import audit

STATE = {
    **audit.SUPPORT,
    'pass': '本地通过',
    'special': '专用入口通过',
    'excluded': '操作集层除外',
    'unknown': '未识别',
    'special-path': '专用入口',
    'unclassified': '当前组合无界面证据',
    'internal': '内部占位',
    'retained': '已有字段可编辑',
    'preserve-only': '保留原值，不提供编辑',
    'studio-only': 'Studio 扩展',
    'placeholder': '占位项',
    'unavailable': '客户端未启用',
    'review': '待核对',
    'key-mismatch': '按键标注冲突',
    'no-client-label': '语言资源未匹配',
    'unobserved': '未采样',
    'sampled': '已采样',
    'not-selected': '未见选择入口',
    'experimental': '参数顺序待实测',
    'preserve-raw': '保留原始整数',
}


def pretty(value):
    if isinstance(value, list):
        return ' / '.join(pretty(x) for x in value)
    if value is False:
        return '否'
    if value is True:
        return '是'
    return str(value) if value is not None else '—'


def review_extras(tables, data):
    """Keep non-selector tokens visible, separate from actual controls."""
    picked = {(x['category'], x['id']) for x in data['commands']}
    return [
        {'category': c, 'id': i, 'token': token, 'status': 'not-selected'}
        for c in ('gamepad', 'keyboard', 'mouse', 'action')
        for i, token in tables[c].items()
        if (c, i) not in picked
    ]


def tabs(data, details, changes):
    def make(title, path, columns, note, rows):
        return {'title': title, 'path': path, 'cols': columns.split('|'), 'note': note, 'rows': rows}

    def row(values, obj, flag=None):
        return [[pretty(x) for x in values], flag or obj['status'], obj]

    def state(x):
        return STATE.get(x, x)

    def replacement(x):
        return state(x) if isinstance(x, str) else x

    def parameter(x):
        fallback = next((t.get('studio_label') for t in x['targets'] if t.get('studio_label')), None)
        label = x['zh'] or fallback or x['token']
        measure = ' – '.join(f'{i:g}' for i in x['display']) if x['display'] else ''
        if x['unit']:
            measure += ' ' + (x['unit_label']['zh'] or x['unit'])
        passed = sum(t['readback'] for t in x['targets'])
        return row(
            [
                x['setting_id'],
                label,
                x['key'],
                x['mode_zh'] or x['mode'],
                measure or x['kind'],
                str(passed) + ' / ' + str(len(x['targets'])),
            ],
            x,
        )

    def test(r):
        return row(
            [
                r['setting_id'],
                r['key'],
                r['source'],
                r['mode'],
                r['activation'] or '—',
                f"{r['minimum']} / {r['maximum']} / {r['default']}",
            ],
            r,
        )

    def command(x):
        return row(
            [
                x['category'],
                x['id'],
                x['zh'] or x['en'] or x['token'],
                x['prefix'],
                x['vdf_token'],
                len(x['tested']),
            ],
            x,
        )

    return [
        make(
            '补齐与修正',
            'changes.csv',
            '分类|位置或指令|VDF 关键字|之前|现在',
            '在同一套 Steam 定义上比较两次 Studio 测试。每行可展开查看。缺少旧报告时此页为空。',
            [
                row(
                    [
                        x['group'],
                        x['location'],
                        x['key'],
                        replacement(x['previous']),
                        ('已补齐' if x['previous'] == 'gap' else '已完善')
                        if x['current'] == 'pass'
                        else replacement(x['current']),
                    ],
                    x,
                    'pass' if x['fixed'] else 'review',
                )
                for x in changes
            ],
        ),
        make(
            '参数表',
            'settings.csv',
            '编号|中文名称|VDF 字段|英文名称|界面定义|采样条数',
            '同一编号可能因输入源、行为或设备显示不同名称。展开可查看全部匹配项和已知原始取值。',
            [
                row(
                    [
                        x['setting_id'],
                        x['name_zh'],
                        x['key'],
                        x['name_en'],
                        len(x['variants']),
                        x['runtime_count'],
                    ],
                    x,
                )
                for x in data['settings']
            ],
        ),
        make(
            '控件与单位',
            'coverage.csv',
            '编号|控件|VDF 字段|所属行为或按法|显示刻度|通过路径',
            '一个控件可能对应多条编辑路径。下方显示各来源的本地验证结果、条件、选项值和单位。专用控件单独验证。',
            [parameter(x) for x in data['descriptors']],
        ),
        make(
            '输入行为',
            'source-modes.csv',
            '来源|输入源|行为|模式|证据',
            '设备条件不明的通用候选和 Studio 独有行为独立列出。现有菜单的引用与新建菜单有不同限制。',
            [
                row(
                    [
                        x['source_zh'],
                        x['source'] or x['source_id'],
                        x['mode_zh'],
                        x['mode'],
                        x['evidence'],
                    ],
                    x,
                )
                for x in data['matrix']
            ],
        ),
        make(
            '映射指令',
            'commands/commands.csv',
            '类型|编号|指令|绑定类型|VDF 名称|测试值组数',
            '只核对选择器中的指令及本地映射读写。系统电源操作仅验证确认页与生成的配置，不执行指令。',
            [command(x) for x in data['commands']],
        ),
        make(
            '指令参数',
            'commands/parameters.csv',
            '指令|参数|内部名称|范围或选项|界面初值|单位',
            '初值来自客户端弹窗，不会自动写入文件。灯光的原始数值和界面百分比不能直接等同。两项实验性视角指令仍需 Steam 回读。',
            [
                row(
                    [
                        x['vdf_token'],
                        field['zh'] or field['en'],
                        field['field'],
                        field.get('bounds') or field.get('choices') or field['kind'],
                        field.get('dialog_default'),
                        field.get('unit') or '—',
                    ],
                    dict(
                        **field,
                        id=x['id'],
                        command=x['vdf_token'],
                        status=x['status'],
                        verified_in_steam=x['verified_in_steam'],
                        tested=x['tested'],
                    ),
                    x['parameter_check']
                    if x['status'] == 'pass' and x['parameter_check'] != 'local'
                    else x['status'],
                )
                for x in data['commands']
                for field in x['dialog_controls']
            ],
        ),
        make(
            '原生采样',
            'native.csv',
            '编号|字段|输入源|模式|按法|最小 / 最大 / 默认',
            '逐条保留客户端返回的整数。可能出现反向范围或特殊默认值。同一编号出现在内部表中不代表当前组合有可见入口。',
            [test(x) for x in data['runtime']],
        ),
        make(
            '设备',
            'devices/index.csv',
            '编号|设备|内部类型|模板|采样组|条件规则',
            '模板匹配及配置类型与实物测试分开统计。所有型号均未执行硬件验收。',
            [
                row(
                    [
                        x['id'],
                        x['label'],
                        x['controller_type'],
                        x['templates'],
                        x['sampled_pairs'],
                        x['conditional_rules'],
                    ],
                    x,
                    'sampled' if x['sampled_pairs'] else 'unobserved',
                )
                for x in details['devices']
            ],
        ),
        make(
            '翻译核对',
            'localization/review.csv',
            '语言|词条|客户端标注|参考值',
            '资源缺词时保留原始键和可用参考。按键冲突用 VDF 名称核对，避免错误重命名。',
            [
                row([x['language'], x['token'], x['client'], x['alternative']], x, x['issue'])
                for x in details['languages']
            ],
        ),
        make(
            '其他名称',
            'commands/unlisted.csv',
            '类别|编号|名称',
            '原生名称表中存在，但在这版选择器中没有找到的目标。可能为历史、保留或内部指令，未据此增加可执行入口。',
            [row([x['category'], x['id'], x['token']], x) for x in details['unlisted']],
        ),
    ]


def summary_cards(s):
    old, new = s.get('before'), s['after']

    def card(name, key, total=None, footer=''):
        text = f"{new[key]:,}"
        if total:
            text += f" / {new[total]:,}"
        previous = f"之前 {old[key]:,}　" if old else ''
        return [name, text, previous + footer]

    commands = new['counts']['commands']
    return [
        card('可在本地编辑的参数编号', 'ui_editable_ids', 'ui_ids', '按编号去重'),
        card('界面定义', 'ui_variants_with_all_paths', 'ui_definitions', '含条件变体'),
        card('可比较的控件路径', 'route_ok', 'route_checks', '含专用入口'),
        [
            '选择器指令',
            f"{commands.get('pass', 0):,} / {sum(commands.values()):,}",
            '操作集层、停用和占位项单列',
        ],
    ]


def page(s, data, details, changes):
    new = s['after']
    late = new['counts']['matrix'].get('deferred', 0)
    notes = [
        (
            f"读取 {s['client']['js']} 个界面资源文件、{s['client']['templates']} 份自带模板。"
            f"原生缓存有 {new['raw_sources']} 组，含 {new['raw_modes']} 条行为记录与 {new['raw_activations']} 条按法记录。"
        ),
        (
            f"按来源比对后，{s['disk_routes']:,} 条路径做了落盘回读，{s['memory_only']:,} 条仅在内存回读。"
            f"Studio 独立测试覆盖 {new['studio_fields']:,} 个字段实例，完成 {new['studio_writes']:,} 次取值检查和 {new['actual_reset_checks']:,} 次还原检查。"
        ),
        (
            f"{late} 个来源和行为组合需要设备条件证据。未将内部占位符、未知编号或未激活的候选项写入布局。"
            "这里的结果仅代表本地编辑与回读，Steam 实际应用、重写和硬件响应仍需另行验证。"
        ),
    ]
    payload = {
        'steam': s['steam'],
        'cards': summary_cards(s),
        'notes': notes,
        'tabs': tabs(data, details, changes),
        'states': STATE,
    }
    js = json.dumps(payload, ensure_ascii=False, separators=(',', ':'))
    for mark in ('<', '>', '&', '\u2028', '\u2029'):
        js = js.replace(mark, '\\u' + format(ord(mark), '04x'))
    return HTML.replace('REPORT_DATA', js)


def instructions(s):
    n = s['after']
    return f"""# SISR Studio · Steam Input 配置审计

Steam 文件版本 {s['steam']}。双击 index.html 离线查阅，按编号、中文、英文或 VDF 键搜索。点击任意结果可展开证据。

## 如何理解结果

- 当前客户端读取到 {n['ui_ids']} 个有界面定义的编号、{n['ui_definitions']} 条定义。一个编号可用于多种按法、行为或设备。settings.csv 还列出历史字段、内部编号和未识别项。
- coverage.csv 的每行是一项界面定义与一个输入源的组合。disk_save 和 disk_readback 来自临时文件测试。专用入口以 disk_readback 为准，仅做内存验证的旧报告单列。设备筛选和条件来自静态资源，未逐台复现可见性。
- 当前观测的最小值、最大值和默认值保留原始整数。没有读到的默认值保持未知。相同编号在不同设备、模式和按法上可能有不同含义，不能用一个组合推导其他组合。原始值超范围时请先检查特殊值、反向范围和位掩码。
- virtual-menus 中引用已有菜单与新建菜单的范围不同。设备或客户端限定行保留供后续核实，不计入已通过的选择器组合。
- commands/commands.csv 包含可见、受限、停用和占位指令。commands/unlisted.csv 单列仅在名称表发现的额外目标。操作集层不在本次修改范围。
- commands/parameters.csv 单列 {n['command_forms']} 种指令的 {n['command_fields']} 个子参数。鼠标回位可不写、关闭或开启，参考[社区鼠标配置](https://www.reddit.com/r/SteamController/comments/cc29sg)。灯光额外数值保留整数写法，参考[公开灯光 VDF](https://gist.github.com/Blucky87/bdff60a8d7feca5bcf82a0853db3a476)。这些是个例，不能代替当前客户端的回读。
- 转动视角和朝着输入方向的参数按当前客户端字段顺序试写。旧的无参数绑定照常保留，未在原生配置中验证这两组参数的序列化顺序。
- 本地检查不触发系统电源、灯光或游戏操作。没有打开 Steam Input 编辑器，没有修改真实配置，也没有验证 Steam 接受或重写每个新值。实际按键反馈、设备能力和冲突请以对应的手柄与游戏为准。
- client/resources.json 记录提取依据的文件摘要。文件夹内 files.sha256.json 可校验此报告。HTML 不联网。
- 已观察到的原生参数与旧版六列 CSV 做精确去重。旧表独有的观察记为类型与样式 -1，不归入当前 Steam 版本的兼容性基线。

## 开发者复测

使用项目根目录下的 PowerShell，先按项目说明准备 Rust 环境。每次用新目录保存测试报告。任选准备好的隔离测试布局目录赋给 SISR_QA_LAYOUT_FIXTURES，不设置时跳过可选样本批次。

~~~powershell
$work = Join-Path $env:TEMP ('sisr-audit-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
$env:SISR_QA_LAYOUT_REPORT = Join-Path $work 'studio'
New-Item -ItemType Directory -Path $env:SISR_QA_LAYOUT_REPORT | Out-Null
cargo test layout_editor::tests -- --test-threads=1 --include-ignored
$steam = (Get-ItemProperty 'HKCU:\\Software\\Valve\\Steam').SteamPath
$version = (Get-Item (Join-Path $steam 'steam.exe')).VersionInfo.FileVersion
node tools/qa/read-steam-schema.mjs --out "$work/raw"
python -B tools/qa/steam_schema/build.py --steam $steam --studio $env:SISR_QA_LAYOUT_REPORT --cache "$work/raw/native-$version.json" --output "$work/audit"
~~~

Node 22 以上的采集器仅查询已存在的本机 Steam 共享上下文。客户端未缓存布局或未启用调试时可跳过 Node 命令并去掉 --cache，仍能做静态核对。不会代为开启远程调试。不要用历史记录代替当前版本的采样。

- 追加 --csv 旧路径/catalog.csv 可只读合并旧采样。--before 指向另一份同格式的 Studio 输出，可生成修正前后差异。
- 追加 --previous 旧审计目录即可生成 compatibility/changes.csv。未重新采样的项目记为 not_resampled。
- 单独比较两份报告可用 python -B tools/qa/steam_schema/compare.py 旧目录 新目录 差异.csv。
- 在专用副本内一次改一个参数，用 python -B tools/qa/steam_schema/vdf.py 初始.vdf 改后.vdf --single 核对，再做恢复和重新打开。只输出数值设置，不输出按键内容。vdf 目录附带的合成示例验证了 15% 对应 150，复原时移除新增字段。
- 自动化检查可用 python -B -m unittest discover -s tools/qa/steam_schema 和 node --test tools/qa/read-steam-schema.test.mjs。
"""


HTML = r"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<meta content="width=device-width, initial-scale=1" name="viewport">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:">
<title>SISR Studio · Steam Input 配置审计</title>
<style>
:root{color-scheme:dark;--bg:#0e141b;--line:#303d4a;--surface:#19232e;--muted:#a5b8ca;--blue:#70cfff;--green:#87debd}
*{box-sizing:border-box}body{background:var(--bg);color:#edf4ff;margin:0;font:14px/1.55 "Segoe UI","Microsoft YaHei UI",sans-serif}
main{max-width:1470px;margin:auto;padding:30px clamp(14px,4vw,60px) 36px}
.brand{font:600 14px/1.3 "Segoe UI",sans-serif;letter-spacing:.5px;color:#cbdeed;display:flex;align-items:center;gap:11px}
svg{display:block;width:30px;height:30px}.brand span{width:1px;height:15px;background:#3b4a5a}
header,.cmd,footer,.pager{display:flex;align-items:center;flex-wrap:wrap;gap:10px}
header,footer{justify-content:space-between}h1{margin:18px 0 0;font-size:clamp(24px,3vw,34px);font-weight:650;letter-spacing:.02em}
p{color:var(--muted);margin:5px 0}button,a,input,select{font:inherit;color:inherit;text-decoration:none}
a{color:var(--blue)}a:hover{text-decoration:underline}button,a,select,summary,tr.trigger{cursor:pointer}
button,input,select{border:1px solid #394756;border-radius:6px;min-height:38px;background:#243141;padding:6px 13px}
button:hover:not(:disabled),select:hover{background:#34465b}button:disabled{opacity:.45;cursor:default}
button:focus-visible,summary:focus-visible,a:focus-visible,input:focus-visible,select:focus-visible,.trigger:focus-visible{outline:2px solid var(--blue);outline-offset:1px}
#cards{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px;margin:24px 0 16px}
article{background:linear-gradient(145deg,#1c2a37,#18212c);border:1px solid var(--line);border-radius:9px;padding:15px 19px}
article span{font-weight:500;color:#bfd0e0}article strong{display:block;font-size:clamp(23px,2vw,31px);font-weight:600;color:white;line-height:1.2;margin:7px 0}
article:first-child strong{color:var(--blue)}small,footer{font-size:13px;color:var(--muted)}
details{background:#13222d;border-left:3px solid #349ace;padding:10px 16px;margin:0 0 14px}
summary{color:#b5ddf5;font-weight:500}details p{margin:7px 0}
nav{display:flex;gap:4px;overflow:auto;border-bottom:1px solid var(--line)}
nav button{position:relative;white-space:nowrap;color:#b7c6d8;border:0;border-bottom:3px solid transparent;border-radius:0;background:none;min-height:52px;padding:8px 12px;font-weight:500}
nav button[aria-pressed=true]{border-color:#38adff;color:#83ceff;background:#192935}
.cmd{margin:16px 0 9px}.cmd a{margin-left:auto}.cmd input{width:min(440px,100%);background:#0b1016}
input::placeholder{color:#8fa4b7}.cmd select{max-width:100%}
#note{margin:9px 0 14px;line-height:1.6}
.wrap{max-width:100%;overflow:auto;border:1px solid var(--line);border-radius:8px}
table{width:100%;border-collapse:collapse;font-size:13.5px;text-align:left}
td,th{padding:11px 14px;border-bottom:1px solid var(--line);vertical-align:top;overflow-wrap:anywhere;min-width:88px}
thead th{white-space:nowrap;color:var(--muted);font-weight:500;background:#222e3b}
td:first-child{color:#b8d3e5;white-space:nowrap}td:last-child{width:1%;white-space:nowrap;text-align:right}
th:last-child{text-align:right}tr:last-child td{border-bottom:none}
.trigger{background:#17202a}.trigger:nth-child(even){background:#141d27}
.trigger[aria-expanded=true],.trigger:hover{background:#223448}
.trigger td:first-child:before{content:"›";display:inline-block;color:var(--blue);margin-right:9px;line-height:.8;font-size:17px}
.trigger[aria-expanded=true] td:first-child:before{transform:rotate(90deg)}
.mono{font:13px/1.6 Consolas,monospace;color:#bdd7e9}
pre{white-space:pre-wrap;overflow:auto;word-break:break-word;font:13px/1.55 Consolas,monospace;max-height:440px;color:#bdd8ed;margin:0;background:#101822;text-align:left}
.row-info td{text-align:left;white-space:normal;background:#101822}
.status{padding:3px 8px;border-radius:4px;background:#213447;color:#afd7fa;font-size:12px;display:inline-block;white-space:nowrap}
.yes{color:var(--green);background:#15392f}.warn{background:#402f1e;color:#ffd393}.bad{color:#ffb1ad;background:#4d2831}
#empty{padding:22px;text-align:center}footer{padding-top:14px}.pager span{min-width:62px;text-align:center}.pager button{min-height:32px;padding:4px 11px}
.footlinks{display:flex;flex-wrap:wrap;gap:18px;margin:20px 0}
@media(max-width:1250px){nav{flex-wrap:wrap}}
@media(max-width:970px){#cards{grid-template-columns:repeat(2,minmax(0,1fr))}article{padding:13px}nav{flex-wrap:wrap}nav button{min-height:40px;padding:6px 10px}}
@media(max-width:620px){main{padding:18px 12px}#cards{gap:8px;margin:16px 0 12px}article strong{font-size:21px}article span,small{font-size:12px}.cmd input{width:100%}
nav button{font-size:13px}.cmd>select{flex:1}.cmd{gap:8px}td,th{padding:10px}table{min-width:735px}.brand{font-size:13px}footer{align-items:flex-start;flex-direction:column}}
</style></head><body><main>
<header><div class="brand"><svg viewBox="0 0 32 32" role="img" aria-label="SISR"><rect width="32" height="32" rx="8" fill="#1e82c8"/><path d="M6 18h5l3-10 4 16 3-10 2 4h3" stroke="#fff" stroke-linecap="round" stroke-linejoin="round" stroke-width="2.3" fill="none"/></svg>SISR Studio<span></span>本地测试</div>
<div id="version" class="status"></div></header>
<h1>Steam Input 配置审计</h1>
<p id="intro">按输入源、按法和实际写入字段核对布局。点击表格行可查看证据。</p>
<div id="cards"></div>
<details><summary>测试边界　·　仅验证 Studio 本地读写，Steam 和实机执行待测</summary><div id="scope"></div></details>
<nav id="tabs" aria-label="报告分类"></nav>
<div class="cmd"><input type="search" id="q" placeholder="搜索本页的编号、名称、VDF 关键字" aria-label="搜索当前表格">
<select id="state" aria-label="按状态筛选"></select><button id="clear">重置</button><a id="csv" href="coverage.csv">打开 CSV ↗</a></div>
<p id="note"></p>
<div class="wrap"><table><thead id="labels"></thead><tbody id="results"></tbody></table><div hidden id="empty">当前条件没有记录</div></div>
<footer><span id="count" aria-live="polite"></span><div class="pager"><button id="prev">上一页</button><span id="page"></span><button id="next">下一页</button></div></footer>
<div class="footlinks"><a href="README.md">口径与复测</a><a href="summary.json">统计摘要</a><a href="coverage.csv">完整路径表</a><a href="compatibility/snapshot.json">版本快照</a></div>
</main>
<script id="payload" type="application/json">REPORT_DATA</script>
<script>
'use strict';
const $=id=>document.getElementById(id);
const db=JSON.parse($('payload').textContent);
const node=(tag,value,cls)=>{const n=document.createElement(tag); if(value!=null)n.textContent=value; if(cls)n.className=cls; return n};
const state=x=>db.states[x]||x;
const color=x=>['gap','failed','partial','key-mismatch'].includes(x)?'bad':
    ['pass','disk','special','special-path','sampled'].includes(x)?'yes':
    ['review','experimental','preserve-raw','unknown','deferred','no-client-label','unclassified','retained','preserve-only','not-selected'].includes(x)?'warn':'';
$('version').textContent='Steam '+db.steam;
for(const [title,number,note] of db.cards){
    const n=node('article');n.append(node('span',title),node('strong',number),node('small',note));$('cards').append(n);
}
for(const text of db.notes)$('scope').append(node('p',text));
let current, filtered=[], offset=0;
const limit=20;
const tabs=db.tabs.map((t,i)=>{
    const b=node('button',t.title);b.onclick=()=>choose(i);$('tabs').append(b);return b;
});
function choose(i){
    current=db.tabs[i];
    tabs.forEach((tab,n)=>tab.setAttribute('aria-pressed',n===i));
    $('csv').href=current.path;
    $('note').textContent=current.note;
    const tr=node('tr');
    for(const title of [...current.cols,'核对结果'])tr.append(node('th',title));
    $('labels').replaceChildren(tr);
    const select=$('state');
    select.replaceChildren(new Option('全部状态',''));
    const counts=new Map();
    for(const row of current.rows)counts.set(row[1],(counts.get(row[1])||0)+1);
    for(const [name,n] of counts)select.add(new Option(state(name)+' · '+n,name));
    reset();
}
function reset(){$('q').value='';$('state').value='';filter()}
function filter(){
    const raw=$('q').value.trim().toLowerCase();const selected=$('state').value;
    const number=/^#?(\d+)$/.exec(raw);
    filtered=current.rows.filter(([values,flag,obj])=>{
        if(selected && selected!==flag)return false;
        if(!raw)return true;
        if(number && (obj.setting_id!==undefined || obj.id!==undefined))
            return Number(number[1])===(obj.setting_id??obj.id);
        const content=[...values,state(flag),obj.token,obj.en,obj.zh,obj.source,obj.mode,
                       obj.name_en,obj.name_zh,obj.labels&&JSON.stringify(obj.labels)].join(' ').toLowerCase();
        return raw.split(/\s+/).every(term=>content.includes(term));
    });
    offset=0;render();
}
function render(){
    const rows=$('results');
    rows.replaceChildren();
    for(const [values,flag,obj] of filtered.slice(offset,offset+limit)){
        const tr=node('tr',null,'trigger');tr.tabIndex=0;tr.setAttribute('aria-expanded',false);
        for(const text of values)tr.append(node('td',text,/^[A-Za-z0-9_ .-]+$/.test(text)&&text.includes('_')?'mono':''));
        const last=node('td');last.append(node('span',state(flag),'status '+color(flag)));tr.append(last);
        tr.onclick=()=>{
            if(tr.getAttribute('aria-expanded')==='true'){
                tr.nextElementSibling.remove();tr.setAttribute('aria-expanded',false);return;
            }
            const detail=node('tr',null,'row-info'),cell=node('td');
            cell.colSpan=values.length+1;
            cell.append(node('pre',JSON.stringify(obj,null,2)));detail.append(cell);tr.after(detail);
            tr.setAttribute('aria-expanded',true);
        };
        tr.onkeydown=ev=>{if(ev.key==='Enter'||ev.key===' '){ev.preventDefault();tr.click()}};
        rows.append(tr);
    }
    $('empty').hidden=filtered.length!==0;
    $('count').textContent='当前 '+filtered.length.toLocaleString()+' 条　共 '+current.rows.length.toLocaleString()+' 条';
    $('page').textContent=(filtered.length?1+offset/limit:0)+' / '+Math.ceil(filtered.length/limit);
    $('prev').disabled=offset===0;
    $('next').disabled=offset+limit>=filtered.length;
    document.querySelector('.wrap').scrollLeft=0;
}
$('q').addEventListener('input',filter);$('state').addEventListener('change',filter);$('clear').onclick=reset;
function advance(n){offset+=limit*n;render();$('tabs').scrollIntoView({block:'start'})}
$('prev').onclick=()=>advance(-1);$('next').onclick=()=>advance(1);
choose(db.tabs[0].rows.length?0:1);
</script></body></html>
"""
