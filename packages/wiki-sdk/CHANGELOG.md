# Changelog

## 0.4.0

- `reverseEngineerCodebase` reads source code with a lexer instead of regular expressions, so comments, strings and test code are no longer reported as symbols, and modules, crate dependencies, CLI commands, HTTP routes and database tables are found more reliably.

## 0.3.0

- Initial release of `@zseven-w/wiki-sdk` exposing codebase reverse-engineering (`reverseEngineerCodebase`), Code Knowledge Graph export, `NoemaMemory`, and `OpenLarkClient`.
