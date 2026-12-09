//! Vietnamese demo workspace (`vi-VN`).
//!
//! A small Vietnamese distribution company ("An Phát") using OpenLark for sales planning,
//! order handling and weekly reporting. It keeps the exact ids and structure of
//! [`crate::seed::default_snapshot`] so every view, test fixture and cross-reference still
//! resolves; only the human-facing text, people and numbers are localized.

use crate::formula::recalculate_worksheet;
use crate::model::*;
use crate::seed::default_snapshot;

fn s(v: &str) -> String {
    v.to_string()
}

fn cell(row: usize, col: usize, raw: &str) -> SheetCell {
    SheetCell {
        a1: format!("{}{}", col_index_to_letters(col), row + 1),
        row,
        col,
        raw: raw.to_string(),
        computed: raw.to_string(),
    }
}

/// People in the Vietnamese demo, replacing `Kay` / `Alice` / `Bob`.
const OWNER: &str = "Minh Anh";
const SALES: &str = "Thu Lan";
const OPS: &str = "Quốc Huy";

fn person(name: &str) -> &'static str {
    match name {
        "Kay" => OWNER,
        "Alice" => SALES,
        "Bob" => OPS,
        _ => OWNER,
    }
}

fn when(v: &str) -> String {
    v.replace("今天", "Hôm nay")
        .replace("昨天", "Hôm qua")
        .replace("删除于", "Đã xoá")
        .replace("刚刚", "Vừa xong")
        .replace(" 分钟前", " phút trước")
}

/// Vietnamese demo snapshot. Select it with `OPENLARK_DEMO_LOCALE=vi` (or `OPENLARK_LOCALE=vi`)
/// (see [`crate::seed::default_snapshot_from_env`]).
pub fn vietnamese_snapshot() -> WorkspaceSnapshot {
    let mut snap = default_snapshot();

    snap.user.email = s("minhanh@anphat.example");
    snap.user.name = s(OWNER);
    snap.user.title = s("Giám đốc kinh doanh");
    snap.user.department = s("Ban giám đốc");
    snap.user.initials = s("MA");

    snap.workspaces[0].name = s("Không gian của Minh Anh");
    snap.workspaces[1].name = s("Công ty TNHH Thương mại An Phát");

    let collab = [
        (OWNER, "minhanh@anphat.example", "MA", "Chủ sở hữu"),
        (SALES, "thulan@anphat.example", "TL", "Được sửa"),
        (OPS, "quochuy@anphat.example", "QH", "Chỉ xem"),
    ];
    for (c, (name, email, initials, role)) in snap.collaborators.iter_mut().zip(collab) {
        c.name = s(name);
        c.email = s(email);
        c.initials = s(initials);
        c.role = s(role);
    }

    let wiki = [
        (
            "Sổ tay kinh doanh",
            "Quy trình bán hàng, chính sách giá, mẫu báo giá và kịch bản tư vấn",
        ),
        (
            "Sổ tay vận hành kho",
            "Nhập – xuất kho, kiểm kê, giao hàng và đối soát công nợ",
        ),
    ];
    for (w, (name, desc)) in snap.wiki_spaces.iter_mut().zip(wiki) {
        w.name = s(name);
        w.description = s(desc);
        w.updated_at = when(&w.updated_at);
    }

    let org = [
        (
            OWNER,
            "minhanh@anphat.example",
            "Ban giám đốc",
            "Giám đốc kinh doanh",
        ),
        (
            SALES,
            "thulan@anphat.example",
            "Phòng kinh doanh",
            "Trưởng nhóm sales",
        ),
        (
            OPS,
            "quochuy@anphat.example",
            "Phòng vận hành – kho",
            "Điều phối kho vận",
        ),
    ];
    for (m, (name, email, dept, title)) in snap.org_members.iter_mut().zip(org) {
        m.name = s(name);
        m.email = s(email);
        m.department = s(dept);
        m.title = s(title);
    }

    if let Some(ch) = snap.channels.first_mut() {
        ch.name = s("Nhóm kinh doanh An Phát");
        ch.topic = s("Chốt đơn cuối năm & chăm sóc khách đại lý");
        ch.last_message_preview =
            s("Thu Lan: Đã chốt thêm 12 đơn đại lý, cập nhật vào bảng doanh thu Q4");
    }
    if let Some(m) = snap.messages.first_mut() {
        m.sender_name = s(SALES);
        m.sender_initials = s("TL");
        m.content = s("Em đã cập nhật kế hoạch triển khai CRM, anh chị xem phần phân quyền đội sales giúp em nhé.");
    }
    if let Some(n) = snap.notifications.first_mut() {
        n.title = s("Kế hoạch triển khai CRM vừa được cập nhật");
        n.body = s("Minh Anh đã sửa mục \"Lộ trình 4 tuần\"");
    }

    let titles: &[(u64, &str)] = &[
        (1, "Kế hoạch kinh doanh 2027"),
        (10, "Kế hoạch triển khai CRM cho đội sales"),
        (11, "Quy trình xử lý đơn hàng"),
        (12, "Biên bản họp giao ban tuần 49"),
        (20, "Dự báo doanh thu Q4/2026"),
        (30, "Theo dõi việc phòng kinh doanh"),
        (40, "Báo cáo kết quả kinh doanh 2026"),
        (50, "Sơ đồ quy trình bán hàng"),
        (91, "Báo cáo tuần (bản cũ)"),
        (92, "Biên bản họp 03/11"),
        (93, "Bảng giá 2025 (hết hiệu lực)"),
    ];
    let folder_name = "Kế hoạch kinh doanh 2027";
    let home_name = "Không gian của Minh Anh";
    for d in snap.docs.iter_mut() {
        if let Some((_, t)) = titles.iter().find(|(id, _)| *id == d.id) {
            d.title = s(t);
        }
        d.creator_name = s(person(&d.creator_name));
        d.location = if d.location == "产品规划" {
            s(folder_name)
        } else {
            s(home_name)
        };
        d.updated_at = when(&d.updated_at);
        d.deleted_at = d.deleted_at.as_deref().map(when);
    }

    snap.doc_contents = vec![
        DocContent {
            doc_id: 10,
            revision: 7,
            markdown: s("## Mục tiêu\n\nĐưa toàn bộ lead, cơ hội và đơn hàng của đội sales về một nơi, thay cho file Excel và tin nhắn Zalo rời rạc.\n\n- Mỗi lead có người phụ trách và hạn chăm sóc tiếp theo\n- Báo giá, hợp đồng gắn thẳng vào cơ hội\n- Giám đốc xem doanh số theo tuần mà không cần hỏi từng người\n\n## Lộ trình 4 tuần\n- **Tuần 1**: chuẩn hoá danh sách khách và trạng thái lead\n- **Tuần 2**: nhập dữ liệu cũ, phân quyền theo nhóm\n- **Tuần 3**: chạy thử với 2 nhân viên sales\n- **Tuần 4**: đào tạo cả phòng và chốt báo cáo tuần"),
            callout: Some(s("Nguyên tắc: không có trong CRM thì coi như chưa có khách.")),
            comments: vec![
                DocComment {
                    id: 1,
                    author_name: s(SALES),
                    body: s("Tuần 2 em cần thêm 1 ngày để làm sạch số điện thoại trùng."),
                    created_at: s("21:30"),
                },
                DocComment {
                    id: 2,
                    author_name: s(OPS),
                    body: s("Kho cần thấy đơn đã chốt để chuẩn bị hàng, nhớ mở quyền xem cho bên em."),
                    created_at: s("21:34"),
                },
            ],
        },
        DocContent {
            doc_id: 11,
            revision: 3,
            markdown: s("## Quy trình xử lý đơn hàng\n\n1. Sales nhận yêu cầu qua Zalo, Fanpage hoặc điện thoại\n2. Tạo báo giá, gửi khách xác nhận\n3. Khách chuyển khoản cọc → kế toán xác nhận\n4. Kho soạn hàng, xuất phiếu giao\n5. Giao hàng, thu phần còn lại, đối soát cuối ngày"),
            callout: Some(s("Đơn trên 50 triệu đồng phải có giám đốc duyệt trước khi xuất kho.")),
            comments: vec![],
        },
        DocContent {
            doc_id: 12,
            revision: 4,
            markdown: s("## Họp giao ban tuần 49\n\n**Thành phần:** Minh Anh, Thu Lan, Quốc Huy\n\n- Doanh số tuần đạt 86% kế hoạch, thiếu chủ yếu ở kênh đại lý tỉnh\n- Hàng tồn mã AP-205 còn nhiều, đề xuất chương trình giảm 8% đến 20/12\n- Kho báo chậm giao 3 đơn do thiếu xe ngày thứ Bảy\n\n**Việc cần làm:** Thu Lan gọi lại 15 đại lý chưa đặt hàng tháng 12; Quốc Huy thuê thêm xe cuối tuần."),
            callout: Some(s("Họp tiếp: 9h sáng thứ Hai tuần sau.")),
            comments: vec![],
        },
    ];

    let mut revenue = Worksheet {
        id: 1,
        title: s("Doanh thu Q4"),
        rows: 7,
        cols: 5,
        cells: vec![
            cell(0, 0, "Sản phẩm / dịch vụ"),
            cell(0, 1, "Số lượng"),
            cell(0, 2, "Đơn giá (đ)"),
            cell(0, 3, "Thành tiền (công thức)"),
            cell(0, 4, "Phụ trách"),
            cell(1, 0, "Gói phần mềm bán hàng"),
            cell(1, 1, "120"),
            cell(1, 2, "2500000"),
            cell(1, 3, "=B2*C2"),
            cell(1, 4, SALES),
            cell(2, 0, "Triển khai cho doanh nghiệp"),
            cell(2, 1, "25"),
            cell(2, 2, "45000000"),
            cell(2, 3, "=B3*C3"),
            cell(2, 4, OWNER),
            cell(3, 0, "Khoá đào tạo AI văn phòng"),
            cell(3, 1, "84"),
            cell(3, 2, "3500000"),
            cell(3, 3, "=B4*C4"),
            cell(3, 4, OPS),
            cell(4, 0, "Bảo trì & hỗ trợ năm"),
            cell(4, 1, "16"),
            cell(4, 2, "18000000"),
            cell(4, 3, "=B5*C5"),
            cell(4, 4, OWNER),
            cell(5, 0, "Tổng doanh thu"),
            cell(5, 1, "=SUM(B2:B5)"),
            cell(5, 2, "=AVERAGE(C2:C5)"),
            cell(5, 3, "=SUM(D2:D5)"),
            cell(5, 4, "Tự tính lại"),
        ],
    };
    recalculate_worksheet(&mut revenue);

    let mut costs = Worksheet {
        id: 2,
        title: s("Chi phí vận hành tháng"),
        rows: 5,
        cols: 4,
        cells: vec![
            cell(0, 0, "Khoản chi"),
            cell(0, 1, "Số lượng"),
            cell(0, 2, "Đơn giá tháng (đ)"),
            cell(0, 3, "Tổng tháng"),
            cell(1, 0, "Lương nhân viên kinh doanh"),
            cell(1, 1, "4"),
            cell(1, 2, "12000000"),
            cell(1, 3, "=B2*C2"),
            cell(2, 0, "Thuê kho"),
            cell(2, 1, "1"),
            cell(2, 2, "18000000"),
            cell(2, 3, "=B3*C3"),
            cell(3, 0, "Quảng cáo Facebook & Zalo"),
            cell(3, 1, "1"),
            cell(3, 2, "25000000"),
            cell(3, 3, "=B4*C4"),
            cell(4, 0, "Tổng chi phí"),
            cell(4, 1, "=SUM(B2:B4)"),
            cell(4, 2, "-"),
            cell(4, 3, "=SUM(D2:D4)"),
        ],
    };
    recalculate_worksheet(&mut costs);

    if let Some(wb) = snap.sheets.first_mut() {
        wb.title = s("Dự báo doanh thu Q4/2026");
        wb.sheets = vec![revenue, costs];
    }

    if let Some(base) = snap.bases.first_mut() {
        base.name = s("Theo dõi việc phòng kinh doanh");
        let rows = [
            (
                "Gọi lại 15 đại lý chưa đặt hàng tháng 12",
                OWNER,
                "Chăm sóc khách",
            ),
            ("Gửi báo giá cho Công ty Hoà Bình", SALES, "Báo giá"),
            ("Nhập danh sách khách cũ vào CRM", OPS, "CRM"),
            (
                "Chuẩn bị chương trình giảm giá mã AP-205",
                SALES,
                "Khuyến mãi",
            ),
            ("Đối soát công nợ đại lý quý 4", SALES, "Kế toán"),
            ("Thuê thêm xe giao hàng cuối tuần", OWNER, "Kho vận"),
        ];
        for (r, (title, owner, tag)) in base.records.iter_mut().zip(rows) {
            r.title = s(title);
            r.owner = s(owner);
            r.module_tag = s(tag);
        }
    }

    if let Some(deck) = snap.slides.first_mut() {
        deck.title = s("Báo cáo kết quả kinh doanh 2026");
        let pages = [
            (
                "Kết quả kinh doanh 2026",
                "Công ty TNHH Thương mại An Phát · Ban giám đốc",
                [
                    "Doanh thu cả năm đạt 112% kế hoạch",
                    "Số đại lý hoạt động tăng từ 48 lên 73",
                    "Biên lợi nhuận gộp giữ ở mức 31%",
                ],
                "Mở đầu: tóm tắt kết quả năm.",
            ),
            (
                "Kênh bán và sản phẩm chủ lực",
                "Đại lý tỉnh · Bán lẻ online · Khách doanh nghiệp",
                [
                    "Kênh đại lý đóng góp 54% doanh thu",
                    "Bán lẻ online tăng gấp đôi nhờ Zalo OA",
                    "Gói triển khai doanh nghiệp có giá trị đơn cao nhất",
                ],
                "Cơ cấu doanh thu.",
            ),
            (
                "Kế hoạch 2027",
                "Chuẩn hoá quy trình · Đưa dữ liệu về một nơi",
                [
                    "Triển khai CRM cho toàn bộ đội sales trong quý 1",
                    "Mở thêm 20 đại lý khu vực miền Trung",
                    "Báo cáo doanh số tự động mỗi sáng thứ Hai",
                ],
                "Định hướng năm tới.",
            ),
        ];
        for (p, (title, subtitle, bullets, notes)) in deck.pages.iter_mut().zip(pages) {
            p.title = s(title);
            p.subtitle = s(subtitle);
            p.bullets = bullets.iter().map(|b| s(b)).collect();
            p.notes = s(notes);
        }
    }

    if let Some(board) = snap.boards.first_mut() {
        board.title = s("Sơ đồ quy trình bán hàng");
        let labels = [
            ("ui", "Sales tư vấn & báo giá"),
            ("desktop", "Khách hỏi qua Zalo / Fanpage"),
            ("mobile", "Chốt đơn trên CRM"),
            ("web", "Kho soạn & giao hàng"),
            ("server", "Kế toán đối soát"),
        ];
        for n in board.nodes.iter_mut() {
            if let Some((_, l)) = labels.iter().find(|(id, _)| *id == n.id) {
                n.label = s(l);
            }
        }
        let edges = [
            ("desktop", "Tiếp nhận"),
            ("mobile", "Khách đồng ý"),
            ("web", "Xuất kho"),
            ("server", "Thu tiền"),
        ];
        for e in board.edges.iter_mut() {
            if let Some((_, l)) = edges.iter().find(|(to, _)| *to == e.to) {
                e.label = s(l);
            }
        }
    }

    if let Some(turn) = snap.ai_turns.first_mut() {
        turn.content = s("Chào Minh Anh! Mình là **trợ lý AI tài liệu** của OpenLark.\n\nMình đã đọc *Kế hoạch triển khai CRM*, *Quy trình xử lý đơn hàng*, *Dự báo doanh thu Q4/2026* và bảng *Theo dõi việc phòng kinh doanh*. Bạn có thể hỏi, ví dụ: \"Tuần này còn việc nào quá hạn?\"");
    }

    let memories = [
        ("Mọi lead và đơn hàng phải nằm trong CRM; không ghi nhận doanh số từ tin nhắn Zalo riêng lẻ.", &["CRM", "Đội sales"][..], &["Quy định", "Bán hàng"][..]),
        ("Đơn trên 50 triệu đồng phải có giám đốc duyệt trước khi xuất kho.", &["Đơn hàng", "Kho"][..], &["Phê duyệt"][..]),
        ("Báo cáo doanh số gửi ban giám đốc lúc 9h sáng thứ Hai hằng tuần.", &["Báo cáo tuần"][..], &["Lịch định kỳ"][..]),
        ("Kênh đại lý tỉnh đóng góp khoảng 54% doanh thu năm 2026.", &["Đại lý", "Doanh thu"][..], &["Số liệu"][..]),
        ("Tổng doanh thu Q4 lấy từ ô D6 = SUM(D2:D5) trong bảng Dự báo doanh thu Q4/2026.", &["Doanh thu Q4"][..], &["Tài chính"][..]),
        ("Mã AP-205 tồn kho cao; chương trình giảm 8% áp dụng đến 20/12.", &["AP-205", "Tồn kho"][..], &["Khuyến mãi"][..]),
    ];
    for (m, (body, entities, tags)) in snap.noema.memories.iter_mut().zip(memories) {
        m.body = s(body);
        m.entities = entities.iter().map(|e| s(e)).collect();
        m.tags = tags.iter().map(|t| s(t)).collect();
        m.created_at = when(&m.created_at);
        m.updated_at = when(&m.updated_at);
        m.last_used_at = m.last_used_at.as_deref().map(when);
        if let Some(id) = m.source_doc_id {
            m.source_doc_title = titles.iter().find(|(d, _)| *d == id).map(|(_, t)| s(t));
        }
    }
    let candidates = [
        (
            "Khách mới phải được gọi lại trong vòng 2 giờ làm việc.",
            &["Chăm sóc khách"][..],
            &["Đề xuất"][..],
        ),
        (
            "Trước khi gửi báo cáo năm, đối chiếu doanh thu với số liệu kế toán.",
            &["Báo cáo năm"][..],
            &["Kiểm tra"][..],
        ),
        (
            "Cho phép sales tự giảm giá đến 15% không cần duyệt.",
            &["Chính sách giá"][..],
            &["Cần xem lại"][..],
        ),
    ];
    for (c, (body, entities, tags)) in snap.noema.candidates.iter_mut().zip(candidates) {
        c.body = s(body);
        c.entities = entities.iter().map(|e| s(e)).collect();
        c.tags = tags.iter().map(|t| s(t)).collect();
        c.created_at = when(&c.created_at);
        if let Some(id) = c.source_doc_id {
            c.source_doc_title = titles.iter().find(|(d, _)| *d == id).map(|(_, t)| s(t));
        }
    }
    for a in snap.noema.audit_log.iter_mut() {
        a.actor = s(person(&a.actor));
        a.created_at = when(&a.created_at);
    }
    snap.noema.store_path = s("~/.agent-memory (An Phát)");

    snap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_snapshot_keeps_structure_and_has_no_chinese_text() {
        let base = default_snapshot();
        let vi = vietnamese_snapshot();
        assert_eq!(base.docs.len(), vi.docs.len());
        assert_eq!(
            base.docs.iter().map(|d| d.id).collect::<Vec<_>>(),
            vi.docs.iter().map(|d| d.id).collect::<Vec<_>>()
        );
        assert_eq!(base.bases[0].records.len(), vi.bases[0].records.len());

        let json = serde_json::to_string(&vi).expect("serialize");
        let is_han = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        let leftovers: Vec<&str> = json
            .split('"')
            .filter(|chunk| chunk.chars().any(is_han))
            // `BaseStatus` serializes to fixed Chinese wire values; those are protocol, not demo text.
            .filter(|chunk| !BaseStatus::ALL.iter().any(|st| st.label() == *chunk))
            .collect();
        assert!(
            leftovers.is_empty(),
            "Chinese text left in Vietnamese demo: {leftovers:?}"
        );
    }

    #[test]
    fn vietnamese_revenue_formula_recalculates() {
        let vi = vietnamese_snapshot();
        let sheet = &vi.sheets[0].sheets[0];
        let total = sheet.cells.iter().find(|c| c.a1 == "D6").expect("D6");
        assert_eq!(total.computed, "2007000000");
    }
}
