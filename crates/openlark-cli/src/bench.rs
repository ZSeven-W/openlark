use std::collections::BTreeMap;
use std::time::Instant;

use openlark_core::base_engine::{
    query_records, BaseCellValue, BaseField, BaseRichRecord, FieldType, QueryRecordsOptions,
};
use openlark_core::formula::FormulaEngine;
use openlark_ooxml::xlsx::{read_xlsx, write_xlsx, XlsxCell, XlsxSheet, XlsxWorkbook};
use serde_json::{json, Value};

use crate::error::{CliError, CliResult};

#[derive(Debug, Clone)]
pub struct BenchReport {
    pub json: Value,
    pub passed: bool,
}

pub fn run_benchmarks() -> CliResult<BenchReport> {
    // 1. 10,000-formula incremental recalc latency
    let recalc_sla_ms = 5.0_f64;
    let mut engine = FormulaEngine::new();
    engine.ensure_sheet("Calc");
    for r in 0..10_000usize {
        engine.set_cell("Calc", r, 0, (r + 1).to_string());
        engine.set_cell("Calc", r, 1, format!("=A{}*2", r + 1));
    }
    engine.recalculate_dirty();
    if engine.get_display("Calc", 0, 1) != "2" || engine.get_display("Calc", 9999, 1) != "20000" {
        return Err(CliError::Message(
            "10k-formula initial calculation mismatch".to_string(),
        ));
    }
    // Warm up single-cell edit
    engine.set_cell("Calc", 0, 0, "10");
    engine.recalculate_dirty();

    let t_recalc = Instant::now();
    engine.set_cell("Calc", 0, 0, "42");
    engine.recalculate_dirty();
    let val = engine.get_display("Calc", 0, 1);
    let recalc_ms = t_recalc.elapsed().as_secs_f64() * 1000.0;
    if val != "84" {
        return Err(CliError::Message(format!(
            "10k-formula incremental recalc expected 84, got {val}"
        )));
    }
    let recalc_passed = recalc_ms < recalc_sla_ms;

    // 2. 50,000-cell XLSX DEFLATE write/read latency
    let write_sla_ms = if cfg!(debug_assertions) {
        1500.0_f64
    } else {
        500.0_f64
    };
    let read_sla_ms = if cfg!(debug_assertions) {
        1500.0_f64
    } else {
        400.0_f64
    };

    // Warm up DEFLATE/INFLATE path
    let warm_wb = XlsxWorkbook {
        sheets: vec![XlsxSheet {
            name: "Warm".to_string(),
            cells: (0..200u32)
                .map(|i| XlsxCell::string(i, 0, format!("W-{i}")))
                .collect(),
            ..Default::default()
        }],
        defined_names: Vec::new(),
    };
    let warm_bytes = write_xlsx(&warm_wb).map_err(|e| CliError::Message(e.to_string()))?;
    let _ = read_xlsx(&warm_bytes).map_err(|e| CliError::Message(e.to_string()))?;

    let mut cells = Vec::with_capacity(50_000);
    for r in 0..5_000u32 {
        for c in 0..10u32 {
            if c == 0 {
                cells.push(XlsxCell::string(r, c, format!("Row-{r}")));
            } else {
                cells.push(XlsxCell::number(r, c, (r * 10 + c) as f64));
            }
        }
    }
    let big_wb = XlsxWorkbook {
        sheets: vec![XlsxSheet {
            name: "Data".to_string(),
            cells,
            ..Default::default()
        }],
        defined_names: Vec::new(),
    };

    let t_write = Instant::now();
    let xlsx_bytes = write_xlsx(&big_wb).map_err(|e| CliError::Message(e.to_string()))?;
    let write_ms = t_write.elapsed().as_secs_f64() * 1000.0;

    let mut read_ms = f64::INFINITY;
    let mut parsed_cells = 0usize;
    for _ in 0..2 {
        let t_read = Instant::now();
        let parsed = read_xlsx(&xlsx_bytes).map_err(|e| CliError::Message(e.to_string()))?;
        let dt = t_read.elapsed().as_secs_f64() * 1000.0;
        parsed_cells = parsed.workbook.sheets[0].cells.len();
        if dt < read_ms {
            read_ms = dt;
        }
    }
    if parsed_cells != 50_000 {
        return Err(CliError::Message(format!(
            "50k-cell XLSX roundtrip expected 50000 cells, got {parsed_cells}"
        )));
    }
    let xlsx_passed = write_ms < write_sla_ms && read_ms < read_sla_ms;

    // 3. 100k-record Base query latency
    let base_sla_ms = if cfg!(debug_assertions) {
        250.0_f64
    } else {
        100.0_f64
    };
    let fields = vec![
        BaseField {
            id: 1,
            table_id: 1,
            target_table_id: None,
            link_field_id: None,
            lookup_field_id: None,
            name: "Name".to_string(),
            field_type: FieldType::Text,
            is_primary: true,
            description: None,
            options: Vec::new(),
            option_colors: Vec::new(),
            formula: None,
            position: 0,
            multiple: false,
            default_value: None,
        },
        BaseField {
            id: 2,
            table_id: 1,
            target_table_id: None,
            link_field_id: None,
            lookup_field_id: None,
            name: "Value".to_string(),
            field_type: FieldType::Number,
            is_primary: false,
            description: None,
            options: Vec::new(),
            option_colors: Vec::new(),
            formula: None,
            position: 1,
            multiple: false,
            default_value: None,
        },
    ];

    let mut records = Vec::with_capacity(100_000);
    for i in 0..100_000usize {
        let mut cells = BTreeMap::new();
        cells.insert("1".to_string(), BaseCellValue::Text(format!("Lead {i}")));
        cells.insert("2".to_string(), BaseCellValue::Number((i * 10) as f64));
        records.push(BaseRichRecord {
            id: (i + 1) as u64,
            base_id: 1,
            table_id: 1,
            cells,
            position: i as i32,
            creator_id: None,
            created_at: None,
            updated_at: None,
        });
    }

    let opts = QueryRecordsOptions {
        search: Some("Lead 9999".to_string()),
        limit: Some(100),
        ..Default::default()
    };
    let t_base = Instant::now();
    let base_res = query_records(&records, &fields, &opts);
    let base_ms = t_base.elapsed().as_secs_f64() * 1000.0;
    if base_res.total == 0 {
        return Err(CliError::Message(
            "100k-record Base query unexpectedly returned 0 results".to_string(),
        ));
    }
    let base_passed = base_ms < base_sla_ms;

    let all_passed = recalc_passed && xlsx_passed && base_passed;
    let json = json!({
        "ok": all_passed,
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "benchmarks": [
            {
                "name": "10k_formula_incremental_recalc",
                "elapsedMs": (recalc_ms * 1000.0).round() / 1000.0,
                "slaMs": recalc_sla_ms,
                "passed": recalc_passed,
                "formulaCount": 10_000,
                "result": val,
            },
            {
                "name": "50k_cell_xlsx_deflate_write_read",
                "writeMs": (write_ms * 100.0).round() / 100.0,
                "readMs": (read_ms * 100.0).round() / 100.0,
                "writeSlaMs": write_sla_ms,
                "readSlaMs": read_sla_ms,
                "bytes": xlsx_bytes.len(),
                "cellCount": parsed_cells,
                "passed": xlsx_passed,
            },
            {
                "name": "100k_record_base_query",
                "elapsedMs": (base_ms * 100.0).round() / 100.0,
                "slaMs": base_sla_ms,
                "recordCount": records.len(),
                "matched": base_res.total,
                "passed": base_passed,
            }
        ]
    });

    Ok(BenchReport {
        json,
        passed: all_passed,
    })
}
