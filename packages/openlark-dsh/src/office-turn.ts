type Recent = { path: string; kind: string; current: boolean; sourcePath?: string }
type Mode = 'read' | 'work' | 'status'
type Turn = { number: number; mode?: Mode; release?: () => void }
type Part = { type: string; text?: string; attachment?: { name: string; bytes: number } }

// A positive match needs an office object, an operation and a relevant draft or
// upload. Ambiguous/mixed requests should keep the host's ordinary tool set.
const outside = /代码|源码|编程|脚本|命令行|终端|仓库|依赖|调试|编译|构建|部署|单元测试|运行测试|接口|数据库|插件|程序|爬虫|组件|安装|网页|联网|上网|搜索|天气|发邮件|发送给|上传到|删除文件|重命名|文件夹|目录|路径|权限|解压|截图|画图|绘图|股票|汇率|是否支持|怎么用|https?:\/\/|\b(?:bash|shell|zsh|powershell|python\d*|node|npm|pnpm|git|github|readme|sql|api|cli|javascript|typescript|code|script|debug|deploy|curl)\b|\.(?:tsx?|jsx?|py|sh|go|rs|vue|html|css)\b/i
const sheet = /云端打开的|报价|预算表|费用表|清单|工作表|表格|这张表|这份表|单价|总价|验收费|测试验收|测试费|单元格|(?:这份|这张|当前|导出的)\s*excel|\.xlsx\b/i
const doc = /方案里的|那份方案|这份副本|文档|正文|这份方案|客户方案|改版方案|会议纪要|这份报告|(?:这份|当前|导出的)\s*word|\.docx\b/i
const inspect = /核实|核对|校验|检查|确认一下|查一下|看一下|看看|是多少|算一下|差多少|是否|会.{0,12}(?:变|更新|同步)|联动|跟着变|过期|关联|一致|最新吗/
const change = /导入|导出(?!的|过|了)|另存|改为|改成|改到|调到|降到|降至|提高到|加到|补到|再增加|再加|改好(?!了)|修改|调整|替换|新增|删掉|删除|补充|改动|(?:写|做|拟).{0,18}(?:方案|报告|文档|纪要)|生成.{0,18}(?:方案|报告|文档|表格)|同步.{0,8}(?:方案|文档|正文)|更新.{0,8}(?:方案|文档|报价|表格)|整理成|转成|保存/
const readOnly = /(?:不许|不要|别|无需|不必|不)(?:先|再|直接)?(?:动文件|改动?|修改|保存|写入|导出|同步)|只(?:读|看|查|核实|核对|检查)/
// A preview or a separate output is compatible with keeping the original unchanged.
const reviewOrCopy = /另存(?:为|成|一份|副本)|导出(?:为|成|一份|副本)|给我看(?:看|一下)?改动|把改动给我看|预览(?:一下)?(?:改动|修改)/
const shorthand = /^(?:先)?(?:不要|别|不)(?:改内容|保存)[，,、。\s]*(?:先)?(?:另存一份|给我看改动)[。！!\s]*$/
const reference = /附件|上传|刚发|刚传|这份文件|这个文件|这两个文件|\b(?:excel|word)\b/i
const hypothetical = /(?:如果|假如|要是|是否|会不会|会自动).{0,60}(?:同步|联动|跟着变|自动更新|自动变)/

function mentions(text: string, path: string) {
  const stem = path.replace(/\.openlark\.json$/i, '')
  return text.includes(path) || stem.split(/[\s_.-]+|报价(?:单|表)?|改版方案|客户方案|需求书|项目方案|预算表/)
    .some(part => part.length >= 3 && text.includes(part))
}

function classify(parts: Part[], recent: () => Recent[], cloudActive:boolean): Mode | undefined {
  const text = parts.filter(p => p.type === 'text').map(p => p.text).join('\n').trim()
  if (!text) return
  // Status follow-ups must not offer a new transfer or broaden access to the shell.
  const cloudTopic=/OpenLark|云端|云空间|云附件/i.test(text)
  const followup=cloudActive && /登录|登陆|连上|上传|传上|存好|保存|存上|回执|退出|两份都|哪份还/.test(text)
  if ((cloudTopic || followup) && parts.every(p=>p.type==='text') && !outside.test(text)
      && /登录|登陆|账号|连接|连上|上传|传上|存好|存到|保存|存上|回执|退出|两份都|哪份还|上云/.test(text)
      && /成功|了吗|了没|了嘛|是不是|是否|状态|查一下|核实|哪[份个些]|几份|还有|完了|回执|确认下|都传|已存|已经|了[？?]/.test(text)
      && !/打开|取回|下载|另存|改成|修改|调整|同步|对比|单价|合计|差多少|重新登录|再帮我|顺便|然后|如果没|否则/.test(text)) return 'status'
  // Cloud requests have a UI-only tool, including on a newly opened session.
  if (/(?:OpenLark|云端|云空间|云附件)/i.test(text) && /登录|登陆|打开(?!的|后|了|过)|取回|下载|保存|上传|存到|存入|备份|找回/.test(text)
      && !outside.test(text.replace(/上传到/g, '上传')) && parts.every(part=>part.type==='text')) return 'work'
  if (outside.test(text)) return
  if (/OpenLark|Antigravity|Codex/i.test(text) && /接着|继续|接手|续做|上次|刚才|共享/.test(text)
      && parts.every(p=>p.type==='text') && (sheet.test(text)||doc.test(text)||/\b(?:Excel|Word)\b/i.test(text))) {
    const copy = reviewOrCopy.test(text) || /导出(?!的|过|了)/.test(text)
    if (copy && !/(?:不许|不要|别|无需|不必|不)(?:再|另行|重新)?(?:导出|预览|另存|给我看)/.test(text)) return 'work'
    return readOnly.test(text)||hypothetical.test(text)||!change.test(text)?'read':'work'
  }
  const files = parts.filter(p => p.type !== 'text')
  if (files.some(({ type, attachment: a }) => type !== 'file' || !a || !/\.(xlsx|docx)$/i.test(a.name) ||
      !(a.bytes > 0 && a.bytes <= 2 * 1024 * 1024))) return
  const attached = files.length > 0
  const hasSheet = sheet.test(text)
  const hasDoc = doc.test(text)
  const asked = inspect.test(text)
  const edit = change.test(text)
  const preview = (reviewOrCopy.test(text) || (edit && /先给我看看|预览一下|重新给我预览/.test(text)
    && /降到|调到|再加|再增加|改为|改成|改到|补给/.test(text))) && !/(?:不|不要|别|无需)(?:另存|导出|给我看|预览)/.test(text)
  const noWrite = readOnly.test(text) && !preview
  if (!asked && !edit && !preview) return

  if (attached) {
    if (noWrite || !(hasSheet || hasDoc || shorthand.test(text) || reference.test(text) ||
        files.some(f => text.includes(f.attachment!.name)))) return
    // Reading a native upload requires a new editable copy via openlark_import.
    return 'work'
  }
  const drafts = recent()
  if (preview && shorthand.test(text) && drafts.filter(f => f.current).length === 1) return 'work'
  if (!drafts.some(file => {
    const named = mentions(text, file.path) || (file.sourcePath && mentions(text, file.sourcePath))
    return (file.current || named) && ((file.kind === 'sheet' && hasSheet) ||
      (file.kind === 'doc' && hasDoc) || text.includes(file.path))
  })) return
  if (asked && (noWrite || hypothetical.test(text) || (!edit && !preview))) return 'read'
  if ((edit || preview) && !noWrite) return 'work'
}

export function installOfficeTurns(ctx: any, recent: (agent: any) => Recent[], cloudActive:(agent:any)=>boolean=()=>false) {
  const turns = new Map<object, Turn>()
  const mode = (session: object): Mode | undefined => turns.get(session)?.mode
  if (typeof ctx.on !== 'function' || typeof ctx.effect !== 'function') return mode

  function clear(session: object) {
    const turn = turns.get(session)
    turns.delete(session)
    turn?.release?.()
  }
  ctx.effect(() => () => { for (const session of turns.keys()) clear(session) }, 'openlark: release turn restrictions')
  ctx.on('session/disposed', clear)
  ctx.on('session/event', (session: object, event: { type: string }) => {
    if (event.type === 'turn/start' || event.type === 'turn/end') clear(session)
  })

  // DSH claims synchronously before resolving tools. agent/pre-step is too late.
  ctx.on('agent/inbox/claimed', ({ agent, message, turn }: any) => {
    if (message.source?.kind !== 'user' || agent.session.header?.origin === 'subagent') return
    const session = agent.session
    const previous = turns.get(session)
    clear(session)
    const state: Turn = { number: turn }
    turns.set(session, state)
    // Any additional user input (queued together or steering) may mix intents.
    if (previous?.number === turn) return
    try {
      const selected = classify(message.content, () => recent(agent),cloudActive(agent))
      if (!selected) return
      const tools = agent.ctx.tools
      const allow = tools.definitions().filter((d: { name: string }) => {
        const match = selected === 'status' ? d.name==='openlark_cloud' : selected === 'read' ? ['openlark_recent', 'openlark_read'].includes(d.name)
          : d.name.startsWith('openlark_') || d.name === 'present' || d.name === 'ask_user_question'
        return match && tools.get(d.name, agent) === d
      }).map((d: { name: string }) => d.name)
      if (selected==='status' ? !allow.includes('openlark_cloud') : !allow.includes('openlark_read') || !allow.includes('openlark_recent')) return
      if (message.content.some((p: Part) => p.type === 'file') && !allow.includes('openlark_import')) return
      state.release = tools.restrict({ allow })
      state.mode = selected
    } catch {
      // Optional optimization. An incompatible host or unavailable workspace must not block chat.
    }
  })
  return mode
}
