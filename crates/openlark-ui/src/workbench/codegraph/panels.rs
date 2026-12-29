use super::*;

const ANNOTATIONS: [Kind; 8] = [
    Kind::Requirement,
    Kind::Decision,
    Kind::PullRequest,
    Kind::Commit,
    Kind::Test,
    Kind::Release,
    Kind::Feedback,
    Kind::Rollback,
];
impl Ui<'_> {
    pub(super) fn kind(&self, k: Kind) -> &'static str {
        match k {
            Kind::File => self.tr("文件", "File"),
            Kind::Function => self.tr("函数", "Function"),
            Kind::Type => self.tr("类型", "Type"),
            Kind::Implementation => self.tr("实现", "Implementation"),
            Kind::Test => self.tr("测试", "Test"),
            Kind::Table => self.tr("数据表", "Table"),
            Kind::Column => self.tr("字段", "Field"),
            Kind::Surface => self.tr("外部接口", "Surface"),
            Kind::Route => self.tr("路由", "Route"),
            Kind::Symbol => self.tr("符号", "Symbol"),
            Kind::Requirement => self.tr("需求", "Requirement"),
            Kind::Decision => self.tr("决策", "Decision"),
            Kind::PullRequest => "PR",
            Kind::Commit => self.tr("提交", "Commit"),
            Kind::Release => self.tr("发布", "Release"),
            Kind::Feedback => self.tr("反馈", "Feedback"),
            Kind::Rollback => self.tr("回滚", "Rollback"),
            Kind::Note => self.tr("笔记", "Note"),
        }
    }
    fn relation(&self, r: Relation) -> &'static str {
        match r {
            Relation::Defines => self.tr("定义", "Defines"),
            Relation::Calls => self.tr("调用", "Calls"),
            Relation::Implements => self.tr("实现", "Implements"),
            Relation::UsesTable => self.tr("读写表", "Table access"),
            Relation::Tests => self.tr("测试引用", "Test reference"),
            Relation::Mentions => self.tr("关联", "Mentions"),
            Relation::Dispatches => self.tr("路由分发", "Dispatches"),
            Relation::Imports => self.tr("导入", "Imports"),
            Relation::Changed => self.tr("变更", "Changed"),
        }
    }
    pub(super) fn pager(&self, len: usize, page: usize, n: usize, search: bool) -> Div {
        let mut d = row();
        let key = if search { "cg-search" } else { "cg-list" };
        if page > 0 {
            d = d.child(
                self.button(&format!("{key}-previous"), "←", false, move |v, _| {
                    if search {
                        v.workbench.codegraph.search_page = page - 1
                    } else {
                        v.workbench.codegraph.page = page - 1
                    }
                }),
            );
        }
        let summary = if len == 0 {
            self.tr("未找到可见关系", "No visible match").to_owned()
        } else {
            format!("{} – {} / {}", page * n + 1, ((page + 1) * n).min(len), len)
        };
        d = d.child(text(summary).size(12.).color(self.theme.kit.text_secondary));
        if len > n * (page + 1) {
            d = d.child(
                self.button(&format!("{key}-next"), "→", false, move |v, _| {
                    if search {
                        v.workbench.codegraph.search_page = page + 1
                    } else {
                        v.workbench.codegraph.page = page + 1
                    }
                }),
            );
        }
        d
    }
    fn edge(&self, id: usize, link: bool) -> Div {
        let edge = &self.graph.edges[id];
        let from = &self.graph.nodes[edge.from];
        let to = &self.graph.nodes[edge.to];
        let mut controls = row().gap(9.);
        let selected = self.s.selected;
        if link && edge.from == selected {
            controls = controls.child(
                text(truncate(&from.label, 24))
                    .size(13.)
                    .weight(600)
                    .color(self.theme.kit.text_primary),
            );
        } else {
            let key = if link {
                format!("cg-go-{id}")
            } else {
                format!("cg-from-{id}")
            };
            controls = controls.child(self.pick(edge.from, &key));
        }
        controls = controls.child(self.badge(
            &format!("{}  →", self.relation(edge.relation)),
            self.theme.memory_accent,
            self.theme.memory_soft,
        ));
        if link && edge.to == selected {
            controls = controls.child(
                text(truncate(&to.label, 24))
                    .size(13.)
                    .weight(600)
                    .color(self.theme.kit.text_primary),
            );
        } else {
            let key = if link {
                format!("cg-go-{id}")
            } else {
                format!("cg-to-{id}")
            };
            controls = controls.child(self.pick(edge.to, &key));
        }
        if self.width >= 700. {
            controls = controls.child(div().flex_1());
        }
        controls = controls.child(self.source(&format!("cg-edge-{id}"), &edge.path, edge.line));
        if edge.inferred {
            controls = controls.child(self.badge(
                self.tr("待确认", "Unverified"),
                self.theme.peer_3,
                self.theme.surface_subtle,
            ));
        }
        if link {
            let target = edge.other(self.s.selected);
            let start = self.s.selected;
            controls = controls.child(self.link(
                &format!("cg-follow-{id}"),
                self.tr("追问", "Follow up"),
                false,
                move |v, _| {
                    v.workbench.codegraph.anchor = Some(start);
                    select(v, target)
                },
            ));
        }
        column()
            .gap(6.)
            .child(div().w_full().h(1.).bg(self.theme.border_subtle))
            .child(controls)
    }
    fn links(&self, mut panel: Div, links: &[usize], link: bool) -> Div {
        let page = self.s.page.min(links.len().saturating_sub(1) / 6);
        for id in links.iter().skip(page * 6).take(6) {
            panel = panel.child(self.edge(*id, link));
        }
        panel.child(self.pager(links.len(), page, 6, false))
    }

    pub(super) fn neighborhood(&self) -> Div {
        let links = self.s.neighbors(self.s.selected);
        let detail = self.links(
            self.panel()
                .child(self.header(self.tr("关系与出处", "Relations and sources"))),
            &links,
            true,
        );
        let annotation = self.s.annotation;
        let mut types = row();
        for (i, kind) in ANNOTATIONS.iter().enumerate() {
            types = types.child(self.button(
                &format!("cg-annotate-{i}"),
                self.kind(*kind),
                annotation == i,
                move |v, _| {
                    v.workbench.codegraph.annotation = i;
                },
            ));
        }
        column().child(diagram::render(self,&links)).child(detail).child(self.panel()
            .child(self.header(self.tr("关联项目记录","Link a project record")))
            .child(self.caption(self.tr("手动标注仅保留至重新索引。请导出本机文件，包含明文标注，不含源码。仅可在同一仓库、版本和可见范围恢复，导入后仍需核对。","Export before reindexing. Local files contain plain-text labels, no source. Restore in the same repository, revision and scope. Links remain unverified.")))
            .child(row()
                .child(self.button("cg-events-open",self.tr("导入本机事件","Import local events"),false,|v,_|{v.workbench.request("codegraph","events-open",Value::Null);}))
                .child(self.button("cg-events-save",self.tr("导出本机事件","Export local events"),false,|v,_|{
                    if let Some(text)=v.workbench.codegraph.graph.export_events(){
                        v.workbench.request("codegraph","events-save",Value::String(text));
                    }else{v.workbench.status=v.admin_extras.locale.text("暂无手动标注","No manual events").into();}
                })))
            .child(types).child(self.input("cg-artifact",self.tr("记录名称、编号或来源链接","Title, reference number or source URL")))
            .child(row().child(self.button("cg-attach",self.tr("关联所选节点","Attach to selection"),false,move|v,_|{
                let label=v.workbench.value("cg-artifact").to_owned();
                let s=&mut v.workbench.codegraph;
                if let Some(id)=s.graph.annotate(s.selected,ANNOTATIONS[annotation],&label){
                    s.confirmed_only=false;
                    select(v,id);
                    v.workbench.set("cg-artifact","");
                }else{v.workbench.status=v.admin_extras.locale.text("请填写简短来源","Enter a short source reference").into()}
            }))))
    }
    pub(super) fn path(&self) -> Div {
        let mut panel = self
            .panel()
            .id("cg-path")
            .child(self.header(self.tr("最短关联路径", "Shortest connection")));
        let Some(start) = self.s.anchor else {
            return panel.child(self.caption(self.tr(
                "先设定起点，再搜索并选择终点。",
                "Set a start, then search for and select a destination.",
            )));
        };
        panel = panel.child(
            row()
                .child(self.pick(start, "cg-path-start"))
                .child(text("→").size(16.).color(self.theme.kit.accent))
                .child(self.pick(self.s.selected, "cg-path-end"))
                .child(self.button(
                    "cg-path-clear",
                    self.tr("清除起点", "Clear start"),
                    false,
                    |v, _| {
                        v.workbench.codegraph.anchor = None;
                        mode(v, Mode::Neighbors);
                    },
                )),
        );
        if self.s.selected == start {
            let nearby = self.s.neighbors(start);
            return self.links(
                panel.child(self.caption(self.tr(
                    "搜索另一个终点，或选择下面的相邻节点。",
                    "Find a destination above or choose a neighbor.",
                ))),
                &nearby,
                true,
            );
        }
        let Some(path) = self.s.path() else {
            return panel.child(self.caption(self.tr(
                "当前范围内没有可用路径。",
                "No path within the selected scope.",
            )));
        };
        panel = panel.child(diagram::render_path(self, start, &path));
        panel = self.links(panel, &path, false);
        if path.len() > 16 {
            return panel.child(self.caption(self.tr(
                "路径过长，请选择较近的起点以便核对。",
                "Choose a shorter path to review.",
            )));
        }
        let prompt = self.tr(
            "这条路径会影响哪些功能，需要补哪些测试？",
            "What will this path affect and which tests are missing?",
        );
        let evidence: Vec<_> = path
            .iter()
            .filter_map(|&i| self.graph.evidence(i))
            .collect();
        let mut details = column()
            .p(12.)
            .rounded(9.)
            .bg(self.theme.surface_subtle)
            .child(self.header(self.tr("核对本次引用", "Review this context")));
        for item in &evidence {
            details = details.child(self.caption(&format!(
                "{} · {} · {}",
                item.locator, item.snippet, item.reason
            )));
        }
        panel.child(details)
            .child(self.input("cg-prompt",prompt))
            .child(self.caption(self.tr(
                "仅将上方关系及位置带到本机研究工作室。不会自动上传源码或请求外部模型。",
                "Only the facts and locations above will open in the local studio. No automatic upload or external model call."
            )))
            .child(row().child(self.button("cg-study",self.tr("确认并到工作室追问","Review in studio"),true,move|v,c|{
                let s=&v.workbench.codegraph;
                if s.path().as_deref()!=Some(path.as_slice()) || !path.iter().enumerate().all(|(i,&edge)|s.graph.evidence(edge).as_ref()==evidence.get(i)){return}
                let q=v.workbench.value("cg-prompt").trim().to_owned();
                v.workbench.set("hub-query",if q.is_empty(){prompt.to_owned()}else{q});
                v.workbench.codegraph.reviewed=evidence.clone();
                v.workbench.evidence=evidence.clone();
                v.go_project("studio",c);
            })))
    }

    pub(super) fn impact(&self) -> Div {
        let rows = self
            .graph
            .impact(self.s.selected)
            .into_iter()
            .filter(|x| !x.inferred || !self.s.confirmed_only)
            .collect::<Vec<_>>();
        let page = self.s.page.min(rows.len().saturating_sub(1) / 10);
        let missing = rows
            .iter()
            .filter(|r| !r.test_link && self.graph.nodes[r.id].kind == Kind::Function)
            .count();
        let mut panel = self
            .panel()
            .id("cg-impact")
            .child(self.header(&format!(
                "{}  ·  {} {}",
                self.tr("反向依赖", "Reverse dependencies"),
                missing,
                self.tr("个函数未发现测试引用", "functions without a test reference")
            )))
            .child(self.caption(self.tr(
                "静态引用不代表已执行。可导入本机 LCOV 核对记录。",
                "Static links do not prove execution. Import local LCOV to inspect observed counts.",
            )));
        for item in rows.iter().skip(page * 10).take(10) {
            let n = &self.graph.nodes[item.id];
            let label = match (item.inferred, item.distance) {
                (_, 0) => self.tr("改动点", "Changed"),
                (true, _) => self.tr("待确认", "Unverified"),
                (_, 1) => self.tr("直接", "Direct"),
                _ => self.tr("间接", "Indirect"),
            };
            let mut bar = row()
                .child(self.badge(
                    &format!("{label} · {}", item.distance),
                    self.theme.kit.accent,
                    self.theme.active_bg,
                ))
                .child(self.pick(item.id, &format!("cg-impact-item-{}", item.id)));
            if n.kind == Kind::Function {
                bar = bar.child(self.badge(
                    if item.test_link {
                        self.tr("静态测试引用", "Static test link")
                    } else {
                        self.tr("无测试引用", "No test link")
                    },
                    self.theme.peer_3,
                    self.theme.surface_subtle,
                ));
            }
            if item.distance > 0 {
                let target = item.id;
                let start = self.s.selected;
                bar = bar.child(self.button(
                    &format!("cg-impact-show-{}", item.id),
                    self.tr("看路径", "Trace"),
                    false,
                    move |v, _| {
                        v.workbench.codegraph.anchor = Some(start);
                        select(v, target);
                    },
                ));
            }
            if n.kind == Kind::Function {
                let status = match self.graph.coverage_hits(item.id) {
                    Some(0) => self.tr("未覆盖 · 0 次", "Uncovered · 0").to_string(),
                    Some(hits) => format!("{} · {hits}", self.tr("观测到覆盖", "Covered")),
                    None => self.tr("覆盖未知", "Unknown coverage").to_string(),
                };
                bar = bar.child(self.badge(
                    &status,
                    self.theme.kit.text_primary,
                    self.theme.surface_subtle,
                ));
            }
            panel = panel.child(bar);
        }
        let note=match self.graph.coverage_verified(){
            Some(true)=>self.tr("LCOV · 文件版本已匹配","LCOV · versions matched"),
            Some(false)=>self.tr("LCOV · 已手动关联当前版本，报告版本未完全核验","LCOV · manually bound, version not fully verified"),
            None=>self.tr("只选择本次版本生成的报告。无 VER 的记录由你确认版本。仅匹配相对路径和函数声明行。","Select this revision’s report. You confirm records without VER. Match relative paths and declaration lines only."),
        };
        let mut actions = row().child(self.button(
            "cg-lcov",
            self.tr("关联当前版本 LCOV", "Link LCOV to this revision"),
            false,
            |v, _| {
                if v.workbench.request("codegraph", "lcov-open", Value::Null) {
                    let s = &mut v.workbench.codegraph;
                    s.coverage_request = Some(s.graph.binding().to_owned());
                }
            },
        ));
        if self.graph.coverage_verified().is_some() {
            actions = actions.child(self.button(
                "cg-lcov-clear",
                self.tr("移除报告", "Clear report"),
                false,
                |v, _| {
                    v.workbench.codegraph.coverage_request = None;
                    v.workbench.codegraph.graph.clear_coverage();
                    v.workbench.status.clear();
                },
            ));
        }
        panel
            .child(self.pager(rows.len(), page, 10, false))
            .child(self.caption(note))
            .child(actions)
    }

    pub(super) fn boundary(&self) -> Div {
        let items = self
            .graph
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                self.graph.crosses_boundary(e) && (!self.s.confirmed_only || !e.inferred)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let mut panel = self
            .panel()
            .id("cg-boundary")
            .child(self.header(self.tr("跨模块关系", "Cross-module references")))
            .child(self.caption(self.tr(
                "边界按项目目录划分。选择节点后可以沿引用方向继续查询。",
                "Boundaries are based on project directories. Select a node to explore.",
            )));
        let page = self.s.page.min(items.len().saturating_sub(1) / 6);
        for &id in items.iter().skip(page * 6).take(6) {
            let e = &self.graph.edges[id];
            panel = panel
                .child(self.header(&format!(
                    "{} → {}",
                    self.graph.nodes[e.from].boundary, self.graph.nodes[e.to].boundary
                )))
                .child(self.edge(id, false));
        }
        panel.child(self.pager(items.len(), page, 6, false))
    }

    pub(super) fn diff(&self) -> Div {
        let mut panel = self
            .panel()
            .id("cg-diff")
            .child(self.header(self.tr("选择版本", "Select a revision")));
        for (idx, rev) in self.s.history.revisions() {
            let label = format!(
                "{} · {} · {}{}",
                truncate(&rev.branch, 13),
                truncate(&rev.commit, 9),
                if self.s.omitted.is_empty() {
                    rev.content[..7].to_owned()
                } else {
                    format!("#{}", idx + 1)
                },
                if rev.working { " *" } else { "" }
            );
            let current = &self.s.history.get(self.s.revision).unwrap().revision;
            let mut buttons = row().child(self.button(
                &format!("cg-checkout-{idx}"),
                &label,
                self.s.revision == idx,
                move |v, _| {
                    discard(v);
                    v.workbench.codegraph.refresh(idx);
                    mode(v, Mode::Diff);
                },
            ));
            if idx != self.s.revision
                && rev.branch == current.branch
                && rev.repo == current.repo
                && (current.working || !rev.working)
            {
                buttons = buttons.child(self.button(
                    &format!("cg-base-{idx}"),
                    self.tr("作为基线", "Compare with"),
                    self.s.base == Some(idx),
                    move |v, _| {
                        discard(v);
                        v.workbench.codegraph.set_base(Some(idx));
                        mode(v, Mode::Diff);
                    },
                ))
            }
            panel = panel.child(buttons);
        }
        let Some(snapshot) = self.s.history.get(self.s.revision) else {
            return panel;
        };
        if self.s.omitted.is_empty() {
            panel = panel.child(self.caption(&format!(
                "{} {}  ·  {} {}  ·  {} {}",
                snapshot.count(),
                self.tr("份文件", "files"),
                snapshot.parsed,
                self.tr("份重新解析", "reparsed"),
                snapshot.skipped,
                self.tr("份跳过", "skipped")
            )));
        }
        let Some(previous) = self.s.base.and_then(|i| self.s.history.get(i)) else {
            return panel.child(self.caption(self.tr(
                "选择同一项目和分支的两个快照进行比较。* 表示工作副本。",
                "Index two revisions of this branch to compare. * marks working copies.",
            )));
        };
        let changes = snapshot.diff(previous, |p| !omitted(&self.s.omitted, p));
        let page = self.s.page.min(changes.len().saturating_sub(1) / 12);
        for (i, change) in changes.iter().enumerate().skip(page * 12).take(12) {
            let (name, action, path) = match change {
                Change::Added(path) => (path.clone(), self.tr("新增", "Added"), Some(path)),
                Change::Removed(path) => (path.clone(), self.tr("已删除", "Removed"), None),
                Change::Modified(path) => (path.clone(), self.tr("已修改", "Modified"), Some(path)),
                Change::Renamed { from, to, exact } => (
                    format!("{from} → {to}"),
                    if *exact {
                        self.tr("重命名", "Renamed")
                    } else {
                        self.tr("疑似重命名", "Possible rename")
                    },
                    Some(to),
                ),
            };
            let mut bar =
                row().child(self.badge(action, self.theme.kit.accent, self.theme.active_bg));
            if let Some(node) = path.and_then(|p| {
                self.graph
                    .nodes
                    .iter()
                    .find(|n| n.kind == Kind::File && &n.path == p)
            }) {
                let id = node.id;
                bar = bar.child(self.button(
                    &format!("cg-change-{i}"),
                    self.tr("看影响", "Impact"),
                    false,
                    move |v, _| {
                        select(v, id);
                        mode(v, Mode::Impact)
                    },
                ));
            }
            panel = panel.child(bar).child(self.caption(&name));
            if let Change::Modified(path) = change {
                if let Some(line) = snapshot.first_change(previous, path) {
                    let mut changes = column()
                        .gap(5.)
                        .p(10.)
                        .rounded(8.)
                        .bg(self.theme.surface_subtle)
                        .child(self.caption(&format!(
                            "{} · L{line}",
                            self.tr("首处差异", "First difference")
                        )));
                    for (marker, text) in [
                        ("−", previous.line(path, line)),
                        ("+", snapshot.line(path, line)),
                    ] {
                        changes =
                            changes.child(self.caption(&format!(
                                "{marker}  {}",
                                truncate(text.unwrap_or("—"), 120)
                            )));
                    }
                    panel = panel.child(changes);
                }
            }
        }
        if changes.is_empty() {
            panel.child(self.caption(self.tr("可见文件内容相同。", "No visible file changes.")))
        } else {
            panel.child(self.pager(changes.len(), page, 12, false))
        }
    }
}
