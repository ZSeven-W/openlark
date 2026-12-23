use super::*;

/// Generates or refines an `OpDocument` using OpenLark's Built-in Harness
/// (deterministic offline synthesis with full design-token hygiene, compatible with wasm32 & OHOS).
pub fn generate_op_doc_with_builtin_harness(
    prompt: &str,
    current: &OpDocument,
    page_idx: usize,
    _cfg: &BuiltinHarnessConfig,
    locale: Locale,
) -> (OpDocument, String) {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return (current.clone(), t(locale, "op.harness_empty").to_owned());
    }
    let low = trimmed.to_ascii_lowercase();

    // Incremental refinement mode when prompt asks to add a node/button/card
    if low.contains("add ")
        || trimmed.contains("添加")
        || trimmed.contains("新增")
        || trimmed.contains("加一个")
    {
        let mut updated = current.clone();
        let next_idx = updated.total_node_count() + 1;
        let label: String = trimmed.chars().take(28).collect();
        let mut badge = OpNode::frame(
            format!("harness-node-{next_idx}"),
            format!("AI Element {next_idx}"),
            220.0,
            44.0,
        );
        badge.x = Some(40.0 + ((next_idx % 4) as f32) * 28.0);
        badge.y = Some(40.0 + ((next_idx % 4) as f32) * 24.0);
        badge.corner_radius = Some(OpCornerRadius::Uniform(10.0));
        badge.padding = Some(OpPadding::Pair(10.0, 14.0));
        badge.layout = Some(OpLayout::Horizontal);
        badge.fill = vec![OpFill::solid("#3370FF")];
        let mut txt = OpNode::text(
            format!("harness-text-{next_idx}"),
            "Generated Label",
            label,
            13.0,
            "#FFFFFF",
        );
        txt.font_weight = Some(600);
        badge.children.push(txt);
        let p = page_idx.min(updated.pages.len().saturating_sub(1));
        let _ = updated.add_node_in_front(p, badge);
        return (updated, t(locale, "op.harness_added").to_owned());
    }

    // Template-guided synthesis for rich, clean scenes
    let mut doc = if low.contains("login")
        || low.contains("auth")
        || trimmed.contains("登录")
        || trimmed.contains("注册")
    {
        let mut d = create_blank_op_doc("Login Form");
        if let Some(p) = d.pages.first_mut() {
            p.children.clear();
        }
        let mut card = OpNode::frame("auth-card", "Login Card", 360.0, 290.0);
        card.x = Some(32.0);
        card.y = Some(24.0);
        card.layout = Some(OpLayout::Vertical);
        card.gap = Some(14.0);
        card.padding = Some(OpPadding::Uniform(24.0));
        card.corner_radius = Some(OpCornerRadius::Uniform(14.0));
        card.fill = vec![OpFill::solid("$canvas")];
        card.stroke = Some(OpStroke::solid("$border", 1.0));

        let mut title = OpNode::text("auth-title", "Title", "OpenLark 账号登录", 20.0, "$text");
        title.font_weight = Some(700);
        let mut email = OpNode::frame("auth-email", "Email Input", 312.0, 38.0);
        email.width = Some(OpSize::FillContainer(None));
        email.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        email.padding = Some(OpPadding::Pair(9.0, 12.0));
        email.fill = vec![OpFill::solid("$surface")];
        email.stroke = Some(OpStroke::solid("$border", 1.0));
        email.children.push(OpNode::text(
            "auth-email-ph",
            "Email Text",
            "name@company.com",
            13.0,
            "$text",
        ));

        let mut pass = OpNode::frame("auth-pass", "Password Input", 312.0, 38.0);
        pass.width = Some(OpSize::FillContainer(None));
        pass.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        pass.padding = Some(OpPadding::Pair(9.0, 12.0));
        pass.fill = vec![OpFill::solid("$surface")];
        pass.stroke = Some(OpStroke::solid("$border", 1.0));
        pass.children.push(OpNode::text(
            "auth-pass-ph",
            "Password Text",
            "••••••••••••",
            13.0,
            "$text",
        ));

        let mut cta = OpNode::frame("auth-cta", "Submit Button", 312.0, 40.0);
        cta.width = Some(OpSize::FillContainer(None));
        cta.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        cta.padding = Some(OpPadding::Pair(10.0, 16.0));
        cta.fill = vec![OpFill::solid("$primary")];
        let mut cta_txt = OpNode::text("auth-cta-lbl", "Submit Label", "立即登录", 14.0, "#FFFFFF");
        cta_txt.font_weight = Some(600);
        cta.children.push(cta_txt);

        card.children = vec![title, email, pass, cta];
        let _ = d.add_node(0, None, card);
        d
    } else if low.contains("mobile")
        || low.contains("app")
        || trimmed.contains("移动")
        || trimmed.contains("手机")
        || trimmed.contains("鸿蒙")
    {
        create_starter_op_doc(OpTemplateKind::MobileScreen)
    } else if low.contains("hero")
        || low.contains("landing")
        || trimmed.contains("官网")
        || trimmed.contains("首页")
    {
        create_starter_op_doc(OpTemplateKind::LandingHero)
    } else if low.contains("arch")
        || low.contains("diagram")
        || trimmed.contains("架构")
        || trimmed.contains("系统")
        || trimmed.contains("流程")
    {
        create_starter_op_doc(OpTemplateKind::ArchitectureDiagram)
    } else if low.contains("kit")
        || low.contains("component")
        || trimmed.contains("组件")
        || trimmed.contains("按钮")
    {
        create_starter_op_doc(OpTemplateKind::ComponentKit)
    } else {
        let mut d = create_starter_op_doc(OpTemplateKind::UiCard);
        let short_title: String = trimmed.chars().take(26).collect();
        d.name = short_title.clone();
        d.update_node_text(0, "card-title", &short_title);
        d
    };

    if doc.name.trim().is_empty() {
        doc.name = trimmed.chars().take(26).collect();
    }
    let count = doc.total_node_count();
    (
        doc,
        t(locale, "op.harness_generated").replace("{n}", &count.to_string()),
    )
}
