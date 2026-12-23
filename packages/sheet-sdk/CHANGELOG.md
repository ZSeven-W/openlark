# Changelog — @zseven-w/sheet-sdk

## [0.4.0] - 2026-12-23

- XLSX import accepts the empty styled inline-string cells written by OpenPyXL.
- XLSX import and export support up to 200,000 cells, up from 50,000.

## [0.2.0] - 2026-11-21

### Added & Changed
- Extracted full workbook engine, rules, analytics, charts, pivot tables, collab merge, and XLSX I/O into standalone zero-DOM SDK.
- Added AST + DAG incremental formula engine supporting 125+ Excel functions, dynamic arrays, defined names, custom functions, and Web Worker adapter (`./worker`).
- Added high-level `Workbook` AI-Native facade (`inspect`, `query`, `apply(dryRun)`, `verify`, `createSheetTools`), CSV/TSV interop, and XLSX styles/widths/heights/validations/conditional formats/comments/hyperlinks.
- Achieved 100% V8 unit test coverage.
