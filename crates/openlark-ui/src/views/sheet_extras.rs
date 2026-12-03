//! Spreadsheet full-parity extras:
//! - Formula Bar Autocomplete catalog (165+ `openlark-core::formula` functions) & dropdown
//! - Floating Charts (Bar / Line / Pie), Pivot Table summary drawer (SUM / AVG / COUNT),
//!   and inline cell Sparklines
//! - Merged Cells & Conditional Formatting visuals (Color Scale, Data Bar, Highlight Rules)
//! - Column Filter Popup (unique value checkboxes + sort A-Z / Z-A + clear) & Row/Col Collapse Grouping
//! - Cell History & Sheet Version Restore Panel
//! - Remote Collaborator Selection Boxes
//! - Real XLSX / CSV Import & Export wired to `openlark-ooxml`
//! - AI Formula Assistant Modal (natural-language-to-formula with one-click insert)

use std::collections::{BTreeSet, HashMap, HashSet};

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::formula::recalculate_worksheet;
use openlark_core::model::{col_index_to_letters, parse_a1, RemotePeer, SheetCell, Worksheet};
use openlark_ooxml::{
    format_csv, parse_csv, read_xlsx, write_xlsx, XlsxCell, XlsxMerge, XlsxScalar, XlsxSheet,
    XlsxWorkbook,
};

use crate::app_view::OpenLarkAppView;
use crate::icons;
use crate::theme::OpenLarkTheme;
use crate::views::doc_extras::parse_hex_color;

// ---------------------------------------------------------------------------
// 1. Formula Autocomplete Catalog (165+ functions matching `openlark-core::formula`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct FormulaSpec {
    pub name: &'static str,
    pub category: &'static str,
    pub signature: &'static str,
    pub description: &'static str,
}

macro_rules! fn_spec {
    ($name:expr, $cat:expr, $sig:expr, $desc:expr) => {
        FormulaSpec {
            name: $name,
            category: $cat,
            signature: $sig,
            description: $desc,
        }
    };
}

pub const FORMULA_CATALOG: &[FormulaSpec] = &[
    // Logical & Lambda (14)
    fn_spec!("IF", "逻辑", "IF(condition, true_val, false_val)", "根据条件返回不同结果"),
    fn_spec!("IFS", "逻辑", "IFS(cond1, val1, [cond2, val2], ...)", "多条件分支判断"),
    fn_spec!("SWITCH", "逻辑", "SWITCH(expr, val1, res1, ..., [default])", "按表达式匹配返回对应值"),
    fn_spec!("IFERROR", "逻辑", "IFERROR(value, fallback)", "公式出错时返回备用值"),
    fn_spec!("IFNA", "逻辑", "IFNA(value, fallback)", "结果为 #N/A 时返回备用值"),
    fn_spec!("AND", "逻辑", "AND(logical1, [logical2], ...)", "全部参数为真时返回 TRUE"),
    fn_spec!("OR", "逻辑", "OR(logical1, [logical2], ...)", "任意参数为真时返回 TRUE"),
    fn_spec!("XOR", "逻辑", "XOR(logical1, [logical2], ...)", "逻辑异或运算"),
    fn_spec!("NOT", "逻辑", "NOT(logical)", "对逻辑值取反"),
    fn_spec!("TRUE", "逻辑", "TRUE()", "返回逻辑真 TRUE"),
    fn_spec!("FALSE", "逻辑", "FALSE()", "返回逻辑假 FALSE"),
    fn_spec!("LET", "函数式", "LET(name1, val1, ..., calc)", "定义公式内局部命名变量"),
    fn_spec!("LAMBDA", "函数式", "LAMBDA(param, ..., body)", "创建自定义匿名函数"),
    fn_spec!("MAP", "函数式", "MAP(array, lambda)", "对数组每个元素应用 LAMBDA"),
    fn_spec!("REDUCE", "函数式", "REDUCE(init, array, lambda)", "将数组归约为单个累积值"),
    fn_spec!("SCAN", "函数式", "SCAN(init, array, lambda)", "返回数组逐步累积的中间值"),
    fn_spec!("ARRAYFORMULA", "数组", "ARRAYFORMULA(expr)", "启用数组区域公式计算"),
    // Conditional Aggregation (8)
    fn_spec!("SUMIF", "条件聚合", "SUMIF(range, criteria, [sum_range])", "按单条件对区域求和"),
    fn_spec!("SUMIFS", "条件聚合", "SUMIFS(sum_range, crit_range1, crit1, ...)", "按多条件对区域求和"),
    fn_spec!("COUNTIF", "条件聚合", "COUNTIF(range, criteria)", "统计满足单条件的单元格数量"),
    fn_spec!("COUNTIFS", "条件聚合", "COUNTIFS(crit_range1, crit1, ...)", "统计满足多条件的单元格数量"),
    fn_spec!("AVERAGEIF", "条件聚合", "AVERAGEIF(range, criteria, [avg_range])", "按单条件计算平均值"),
    fn_spec!("AVERAGEIFS", "条件聚合", "AVERAGEIFS(avg_range, crit_range1, crit1, ...)", "按多条件计算平均值"),
    fn_spec!("MAXIFS", "条件聚合", "MAXIFS(max_range, crit_range1, crit1, ...)", "按多条件计算最大值"),
    fn_spec!("MINIFS", "条件聚合", "MINIFS(min_range, crit_range1, crit1, ...)", "按多条件计算最小值"),
    // Math & Trig (40)
    fn_spec!("SUM", "数学", "SUM(number1, [number2], ...)", "计算所有数值或区域的总和"),
    fn_spec!("SUMSQ", "数学", "SUMSQ(number1, [number2], ...)", "计算参数平方和"),
    fn_spec!("PRODUCT", "数学", "PRODUCT(number1, [number2], ...)", "计算参数乘积"),
    fn_spec!("ABS", "数学", "ABS(number)", "返回数值的绝对值"),
    fn_spec!("SIGN", "数学", "SIGN(number)", "返回数值符号 (-1/0/1)"),
    fn_spec!("INT", "数学", "INT(number)", "向下取整为最接近整数"),
    fn_spec!("SQRT", "数学", "SQRT(number)", "计算正平方根"),
    fn_spec!("SQRTPI", "数学", "SQRTPI(number)", "计算 number * π 的平方根"),
    fn_spec!("EXP", "数学", "EXP(number)", "计算自然常数 e 的幂"),
    fn_spec!("LN", "数学", "LN(number)", "计算自然对数"),
    fn_spec!("LOG10", "数学", "LOG10(number)", "计算以 10 为底的对数"),
    fn_spec!("LOG", "数学", "LOG(number, [base])", "计算指定底数的对数"),
    fn_spec!("SIN", "三角", "SIN(angle)", "计算弧度正弦值"),
    fn_spec!("COS", "三角", "COS(angle)", "计算弧度余弦值"),
    fn_spec!("TAN", "三角", "TAN(angle)", "计算弧度正切值"),
    fn_spec!("ASIN", "三角", "ASIN(number)", "计算反正弦值"),
    fn_spec!("ACOS", "三角", "ACOS(number)", "计算反余弦值"),
    fn_spec!("ATAN", "三角", "ATAN(number)", "计算反正切值"),
    fn_spec!("ATAN2", "三角", "ATAN2(x, y)", "根据坐标计算反正切"),
    fn_spec!("RADIANS", "三角", "RADIANS(degrees)", "将角度转换为弧度"),
    fn_spec!("DEGREES", "三角", "DEGREES(radians)", "将弧度转换为角度"),
    fn_spec!("PI", "数学", "PI()", "返回圆周率 π"),
    fn_spec!("RAND", "数学", "RAND()", "返回 [0, 1) 随机数"),
    fn_spec!("RANDBETWEEN", "数学", "RANDBETWEEN(bottom, top)", "返回指定范围随机整数"),
    fn_spec!("ROUND", "数学", "ROUND(number, digits)", "四舍五入到指定小数位"),
    fn_spec!("ROUNDUP", "数学", "ROUNDUP(number, digits)", "远离零方向向上舍入"),
    fn_spec!("ROUNDDOWN", "数学", "ROUNDDOWN(number, digits)", "向零方向向下舍入"),
    fn_spec!("TRUNC", "数学", "TRUNC(number, [digits])", "截断数值小数部分"),
    fn_spec!("MROUND", "数学", "MROUND(number, multiple)", "舍入到指定基数的倍数"),
    fn_spec!("CEILING", "数学", "CEILING(number, [significance])", "向上舍入到最接近的倍数"),
    fn_spec!("CEILING.MATH", "数学", "CEILING.MATH(number, [sig])", "数学方式向上舍入"),
    fn_spec!("FLOOR", "数学", "FLOOR(number, [significance])", "向下舍入到最接近的倍数"),
    fn_spec!("FLOOR.MATH", "数学", "FLOOR.MATH(number, [sig])", "数学方式向下舍入"),
    fn_spec!("MOD", "数学", "MOD(number, divisor)", "返回两数相除的余数"),
    fn_spec!("POWER", "数学", "POWER(number, power)", "计算数值的指定次幂"),
    fn_spec!("POW", "数学", "POW(number, power)", "POWER 别名，计算幂次"),
    fn_spec!("FACT", "数学", "FACT(number)", "计算非负整数阶乘"),
    fn_spec!("COMBIN", "数学", "COMBIN(n, k)", "计算组合数 C(n, k)"),
    fn_spec!("GCD", "数学", "GCD(num1, [num2], ...)", "计算最大公约数"),
    fn_spec!("LCM", "数学", "LCM(num1, [num2], ...)", "计算最小公倍数"),
    fn_spec!("EVEN", "数学", "EVEN(number)", "向上舍入为最接近的偶数"),
    fn_spec!("ODD", "数学", "ODD(number)", "向上舍入为最接近的奇数"),
    // Statistical (28)
    fn_spec!("AVERAGE", "统计", "AVERAGE(num1, [num2], ...)", "计算算术平均值"),
    fn_spec!("AVG", "统计", "AVG(num1, [num2], ...)", "AVERAGE 简写别名"),
    fn_spec!("AVERAGEA", "统计", "AVERAGEA(val1, [val2], ...)", "含文本与逻辑值的平均值"),
    fn_spec!("MIN", "统计", "MIN(num1, [num2], ...)", "返回区域最小值"),
    fn_spec!("MINA", "统计", "MINA(val1, [val2], ...)", "含文本与逻辑值的最小值"),
    fn_spec!("MAX", "统计", "MAX(num1, [num2], ...)", "返回区域最大值"),
    fn_spec!("MAXA", "统计", "MAXA(val1, [val2], ...)", "含文本与逻辑值的最大值"),
    fn_spec!("COUNT", "统计", "COUNT(val1, [val2], ...)", "统计数值单元格个数"),
    fn_spec!("COUNTA", "统计", "COUNTA(val1, [val2], ...)", "统计非空单元格个数"),
    fn_spec!("COUNTBLANK", "统计", "COUNTBLANK(range)", "统计空白单元格个数"),
    fn_spec!("MEDIAN", "统计", "MEDIAN(num1, [num2], ...)", "计算中位数"),
    fn_spec!("MODE", "统计", "MODE(num1, [num2], ...)", "返回众数"),
    fn_spec!("MODE.SNGL", "统计", "MODE.SNGL(num1, ...)", "返回单众数"),
    fn_spec!("STDEV", "统计", "STDEV(num1, [num2], ...)", "计算样本标准差"),
    fn_spec!("STDEV.S", "统计", "STDEV.S(num1, ...)", "计算样本标准差"),
    fn_spec!("STDEVP", "统计", "STDEVP(num1, [num2], ...)", "计算总体标准差"),
    fn_spec!("STDEV.P", "统计", "STDEV.P(num1, ...)", "计算总体标准差"),
    fn_spec!("VAR", "统计", "VAR(num1, [num2], ...)", "计算样本方差"),
    fn_spec!("VAR.S", "统计", "VAR.S(num1, ...)", "计算样本方差"),
    fn_spec!("VARP", "统计", "VARP(num1, [num2], ...)", "计算总体方差"),
    fn_spec!("VAR.P", "统计", "VAR.P(num1, ...)", "计算总体方差"),
    fn_spec!("PERCENTILE", "统计", "PERCENTILE(array, k)", "计算第 k 百分位数"),
    fn_spec!("PERCENTILE.INC", "统计", "PERCENTILE.INC(array, k)", "包含端点的第 k 百分位数"),
    fn_spec!("PERCENTILE.EXC", "统计", "PERCENTILE.EXC(array, k)", "不含端点的第 k 百分位数"),
    fn_spec!("QUARTILE", "统计", "QUARTILE(array, quart)", "计算四分位数"),
    fn_spec!("QUARTILE.INC", "统计", "QUARTILE.INC(array, quart)", "包含端点的四分位数"),
    fn_spec!("LARGE", "统计", "LARGE(array, k)", "返回第 k 大值"),
    fn_spec!("SMALL", "统计", "SMALL(array, k)", "返回第 k 小值"),
    fn_spec!("RANK", "统计", "RANK(number, ref, [order])", "计算数值排名"),
    fn_spec!("RANK.EQ", "统计", "RANK.EQ(number, ref, [order])", "计算并列排名"),
    fn_spec!("SUMPRODUCT", "统计", "SUMPRODUCT(array1, [array2], ...)", "返回对应元素乘积之和"),
    fn_spec!("SUBTOTAL", "统计", "SUBTOTAL(func_num, ref1, ...)", "分类汇总统计"),
    fn_spec!("CORREL", "统计", "CORREL(array1, array2)", "计算皮尔逊相关系数"),
    fn_spec!("SLOPE", "统计", "SLOPE(known_y, known_x)", "计算线性回归斜率"),
    fn_spec!("INTERCEPT", "统计", "INTERCEPT(known_y, known_x)", "计算线性回归截距"),
    // Information (15)
    fn_spec!("NA", "信息", "NA()", "返回 #N/A 错误值"),
    fn_spec!("ISBLANK", "信息", "ISBLANK(value)", "检测是否为空单元格"),
    fn_spec!("ISERROR", "信息", "ISERROR(value)", "检测是否为任意错误值"),
    fn_spec!("ISERR", "信息", "ISERR(value)", "检测是否为非 #N/A 错误"),
    fn_spec!("ISNA", "信息", "ISNA(value)", "检测是否为 #N/A 错误"),
    fn_spec!("ISNUMBER", "信息", "ISNUMBER(value)", "检测是否为数字"),
    fn_spec!("ISTEXT", "信息", "ISTEXT(value)", "检测是否为文本"),
    fn_spec!("ISLOGICAL", "信息", "ISLOGICAL(value)", "检测是否为布尔值"),
    fn_spec!("ISEVEN", "信息", "ISEVEN(number)", "检测是否为偶数"),
    fn_spec!("ISODD", "信息", "ISODD(number)", "检测是否为奇数"),
    fn_spec!("ISFORMULA", "信息", "ISFORMULA(reference)", "检测单元格是否包含公式"),
    fn_spec!("TYPE", "信息", "TYPE(value)", "返回数据类型编号"),
    fn_spec!("ERROR.TYPE", "信息", "ERROR.TYPE(error_val)", "返回错误类型编号"),
    fn_spec!("N", "信息", "N(value)", "将值转换为数字"),
    fn_spec!("T", "信息", "T(value)", "仅保留文本否则返回空串"),
    // Text (24)
    fn_spec!("CONCAT", "文本", "CONCAT(text1, [text2], ...)", "拼接多个文本或区域"),
    fn_spec!("CONCATENATE", "文本", "CONCATENATE(text1, [text2], ...)", "连接多个文本字符串"),
    fn_spec!("TEXTJOIN", "文本", "TEXTJOIN(delim, ignore_empty, text1, ...)", "用分隔符连接多个文本"),
    fn_spec!("LEN", "文本", "LEN(text)", "返回字符串字符数"),
    fn_spec!("UPPER", "文本", "UPPER(text)", "转换为大写字母"),
    fn_spec!("LOWER", "文本", "LOWER(text)", "转换为小写字母"),
    fn_spec!("PROPER", "文本", "PROPER(text)", "单词首字母大写"),
    fn_spec!("TRIM", "文本", "TRIM(text)", "清除多余空格"),
    fn_spec!("CLEAN", "文本", "CLEAN(text)", "移除不可打印控制字符"),
    fn_spec!("LEFT", "文本", "LEFT(text, [num_chars])", "从左侧提取指定字符数"),
    fn_spec!("RIGHT", "文本", "RIGHT(text, [num_chars])", "从右侧提取指定字符数"),
    fn_spec!("MID", "文本", "MID(text, start, num_chars)", "从指定位置提取子串"),
    fn_spec!("FIND", "文本", "FIND(find_text, within_text, [start])", "区分大小写查找子串位置"),
    fn_spec!("SEARCH", "文本", "SEARCH(find_text, within_text, [start])", "不区分大小写查找子串位置"),
    fn_spec!("SUBSTITUTE", "文本", "SUBSTITUTE(text, old, new, [instance])", "替换文本中的指定内容"),
    fn_spec!("REPLACE", "文本", "REPLACE(old_text, start, num, new_text)", "按位置替换字符"),
    fn_spec!("TEXT", "文本", "TEXT(value, format_text)", "按格式代码格式化数值"),
    fn_spec!("VALUE", "文本", "VALUE(text)", "将数字文本转换为数值"),
    fn_spec!("NUMBERVALUE", "文本", "NUMBERVALUE(text, [dec], [grp])", "按区域分隔符解析数值"),
    fn_spec!("FIXED", "文本", "FIXED(number, [decimals], [no_commas])", "格式化为固定小数位文本"),
    fn_spec!("REPT", "文本", "REPT(text, times)", "重复生成文本指定次数"),
    fn_spec!("EXACT", "文本", "EXACT(text1, text2)", "区分大小写比较两文本是否相等"),
    fn_spec!("CHAR", "文本", "CHAR(code)", "根据字符编码返回字符"),
    fn_spec!("CODE", "文本", "CODE(text)", "返回首字符的编码"),
    fn_spec!("SPLIT", "文本", "SPLIT(text, delimiter)", "按分隔符拆分文本为数组"),
    // Date & Time (22)
    fn_spec!("TODAY", "日期时间", "TODAY()", "返回当前日期序列号"),
    fn_spec!("NOW", "日期时间", "NOW()", "返回当前日期时间序列号"),
    fn_spec!("DATE", "日期时间", "DATE(year, month, day)", "由年月日构造日期"),
    fn_spec!("TIME", "日期时间", "TIME(hour, minute, second)", "由时分秒构造时间"),
    fn_spec!("DATEVALUE", "日期时间", "DATEVALUE(date_text)", "解析日期文本为序列号"),
    fn_spec!("TIMEVALUE", "日期时间", "TIMEVALUE(time_text)", "解析时间文本为序列号"),
    fn_spec!("YEAR", "日期时间", "YEAR(serial)", "提取年份"),
    fn_spec!("MONTH", "日期时间", "MONTH(serial)", "提取月份 (1-12)"),
    fn_spec!("DAY", "日期时间", "DAY(serial)", "提取当月第几天 (1-31)"),
    fn_spec!("HOUR", "日期时间", "HOUR(serial)", "提取小时 (0-23)"),
    fn_spec!("MINUTE", "日期时间", "MINUTE(serial)", "提取分钟 (0-59)"),
    fn_spec!("SECOND", "日期时间", "SECOND(serial)", "提取秒数 (0-59)"),
    fn_spec!("DAYS", "日期时间", "DAYS(end_date, start_date)", "计算两个日期相差天数"),
    fn_spec!("DATEDIF", "日期时间", "DATEDIF(start, end, unit)", "按 Y/M/D 计算日期差"),
    fn_spec!("EDATE", "日期时间", "EDATE(start_date, months)", "偏移指定月数后的日期"),
    fn_spec!("EOMONTH", "日期时间", "EOMONTH(start_date, months)", "偏移月数后的月末日期"),
    fn_spec!("WEEKDAY", "日期时间", "WEEKDAY(serial, [type])", "返回星期几"),
    fn_spec!("WEEKNUM", "日期时间", "WEEKNUM(serial, [type])", "返回一年中的第几周"),
    fn_spec!("ISOWEEKNUM", "日期时间", "ISOWEEKNUM(serial)", "返回 ISO 周次"),
    fn_spec!("WORKDAY", "日期时间", "WORKDAY(start_date, days, [holidays])", "计算偏移工作日后的日期"),
    fn_spec!("NETWORKDAYS", "日期时间", "NETWORKDAYS(start, end, [holidays])", "计算两日期间工作日数"),
    fn_spec!("YEARFRAC", "日期时间", "YEARFRAC(start, end, [basis])", "计算两日期占全年比例"),
    // Lookup & Reference (17)
    fn_spec!("VLOOKUP", "查找引用", "VLOOKUP(key, table, col_idx, [approx])", "按首列垂直查找匹配值"),
    fn_spec!("HLOOKUP", "查找引用", "HLOOKUP(key, table, row_idx, [approx])", "按首行水平查找匹配值"),
    fn_spec!("XLOOKUP", "查找引用", "XLOOKUP(key, lookup_arr, return_arr, [not_found])", "双向灵活查找匹配值"),
    fn_spec!("INDEX", "查找引用", "INDEX(array, row_num, [col_num])", "按行列号返回区域中单元格"),
    fn_spec!("MATCH", "查找引用", "MATCH(key, array, [match_type])", "返回匹配项在区域中的位置"),
    fn_spec!("XMATCH", "查找引用", "XMATCH(key, array, [match_mode])", "增强型位置查找"),
    fn_spec!("CHOOSE", "查找引用", "CHOOSE(index, val1, [val2], ...)", "按索引号从列表中选择值"),
    fn_spec!("ADDRESS", "查找引用", "ADDRESS(row, col, [abs])", "生成 A1 单元格地址文本"),
    fn_spec!("TRANSPOSE", "查找引用", "TRANSPOSE(array)", "转置二维数组行列"),
    fn_spec!("ROW", "查找引用", "ROW([reference])", "返回单元格行号"),
    fn_spec!("COLUMN", "查找引用", "COLUMN([reference])", "返回单元格列号"),
    fn_spec!("ROWS", "查找引用", "ROWS(array)", "返回区域总行数"),
    fn_spec!("COLUMNS", "查找引用", "COLUMNS(array)", "返回区域总列数"),
    fn_spec!("OFFSET", "查找引用", "OFFSET(ref, rows, cols, [h], [w])", "按偏移量返回引用区域"),
    fn_spec!("INDIRECT", "查找引用", "INDIRECT(ref_text)", "按文本字符串解析单元格引用"),
    fn_spec!("HYPERLINK", "查找引用", "HYPERLINK(url, [label])", "创建可点击超链接"),
    fn_spec!("IMAGE", "视觉", "IMAGE(url, [alt])", "在单元格内嵌入图片"),
    // Financial (9)
    fn_spec!("PMT", "财务", "PMT(rate, nper, pv, [fv], [type])", "计算等额定期还款额"),
    fn_spec!("PV", "财务", "PV(rate, nper, pmt, [fv], [type])", "计算投资现值"),
    fn_spec!("FV", "财务", "FV(rate, nper, pmt, [pv], [type])", "计算投资终值"),
    fn_spec!("NPV", "财务", "NPV(rate, value1, [value2], ...)", "计算净现值"),
    fn_spec!("IRR", "财务", "IRR(values, [guess])", "计算内部收益率"),
    fn_spec!("NPER", "财务", "NPER(rate, pmt, pv, [fv], [type])", "计算还款总期数"),
    fn_spec!("RATE", "财务", "RATE(nper, pmt, pv, [fv], [type])", "计算每期利率"),
    fn_spec!("SLN", "财务", "SLN(cost, salvage, life)", "直线法折旧额"),
    fn_spec!("DB", "财务", "DB(cost, salvage, life, period)", "固定余额递减法折旧"),
    // Dynamic Array, Regex, Query & Sparkline (11)
    fn_spec!("FILTER", "动态数组", "FILTER(array, include, [if_empty])", "按条件筛选动态数组"),
    fn_spec!("SORT", "动态数组", "SORT(array, [sort_idx], [order])", "对区域进行排序"),
    fn_spec!("SORTBY", "动态数组", "SORTBY(array, by_array, [order])", "按辅助列对区域排序"),
    fn_spec!("UNIQUE", "动态数组", "UNIQUE(array)", "提取区域中唯一值列表"),
    fn_spec!("SEQUENCE", "动态数组", "SEQUENCE(rows, [cols], [start], [step])", "生成等差数字序列"),
    fn_spec!("FLATTEN", "动态数组", "FLATTEN(range1, [range2], ...)", "将多维区域展平为一列"),
    fn_spec!("REGEXMATCH", "正则", "REGEXMATCH(text, regex)", "检测文本是否匹配正则"),
    fn_spec!("REGEXREPLACE", "正则", "REGEXREPLACE(text, regex, replacement)", "按正则替换文本内容"),
    fn_spec!("REGEXEXTRACT", "正则", "REGEXEXTRACT(text, regex)", "按正则提取匹配子串"),
    fn_spec!("QUERY", "查询", "QUERY(data, query_string)", "类 SQL 语法查询汇总表格"),
    fn_spec!("SPARKLINE", "可视化", "SPARKLINE(range, [type])", "在单元格内渲染迷你折线/柱状图"),
];

/// Extract the active function prefix token being typed inside a formula string (`=SUM...`).
pub fn extract_formula_token(raw: &str) -> Option<&str> {
    let trimmed = raw.trim_start();
    let rest = trimmed.strip_prefix('=')?;
    if rest.is_empty() {
        return Some("");
    }
    let bytes = rest.as_bytes();
    let mut start = bytes.len();
    while start > 0 {
        let ch = bytes[start - 1] as char;
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            start -= 1;
        } else {
            break;
        }
    }
    let token = &rest[start..];
    // Avoid triggering on pure cell references like A1, B12, or pure numbers
    if !token.is_empty() && token.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if token.len() >= 2
        && token.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && token.chars().last().is_some_and(|c| c.is_ascii_digit())
        && token.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(token)
}

/// Match formula functions from the 165+ catalog, ranking prefix matches ahead of substring matches.
pub fn match_formula_autocomplete(raw: &str, limit: usize) -> Vec<&'static FormulaSpec> {
    let Some(token) = extract_formula_token(raw) else {
        return Vec::new();
    };
    let q = token.to_ascii_uppercase();
    if q.is_empty() {
        return FORMULA_CATALOG.iter().take(limit).collect();
    }
    let mut prefix = Vec::new();
    let mut contains = Vec::new();
    for spec in FORMULA_CATALOG {
        if spec.name.starts_with(&q) {
            prefix.push(spec);
        } else if spec.name.contains(&q) || spec.description.contains(token) {
            contains.push(spec);
        }
    }
    prefix.into_iter().chain(contains).take(limit).collect()
}

/// Insert a chosen function name into the active formula string, replacing the trailing token.
pub fn apply_formula_autocomplete(raw: &str, fn_name: &str) -> String {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with('=') {
        return format!("={fn_name}(");
    }
    let bytes = trimmed.as_bytes();
    let mut start = bytes.len();
    while start > 1 {
        let ch = bytes[start - 1] as char;
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            start -= 1;
        } else {
            break;
        }
    }
    format!("{}{fn_name}(", &trimmed[..start])
}

// ---------------------------------------------------------------------------
// 2. Charts, Pivot Table, Sparklines, Merged Cells, CondFmt, Filters, Groups
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Pie,
}

impl ChartKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bar => "柱状图",
            Self::Line => "折线图",
            Self::Pie => "饼图",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FloatingChart {
    pub id: u64,
    pub tab_idx: usize,
    pub title: String,
    pub kind: ChartKind,
    pub label_col: usize,
    pub value_col: usize,
    pub start_row: usize,
    pub end_row: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotAgg {
    Sum,
    Avg,
    Count,
}

impl PivotAgg {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "求和 (SUM)",
            Self::Avg => "均值 (AVG)",
            Self::Count => "计数 (COUNT)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotConfig {
    pub row_col: usize,
    pub value_col: usize,
    pub agg: PivotAgg,
}

impl Default for PivotConfig {
    fn default() -> Self {
        Self {
            row_col: 0,
            value_col: 3,
            agg: PivotAgg::Sum,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotRowResult {
    pub group_key: String,
    pub value: f64,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotSummary {
    pub group_header: String,
    pub value_header: String,
    pub rows: Vec<PivotRowResult>,
    pub grand_total: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparklineKind {
    Bar,
    Line,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetSparkline {
    pub tab_idx: usize,
    pub row: usize,
    pub col: usize,
    pub source_range: String,
    pub kind: SparklineKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedRegion {
    pub tab_idx: usize,
    pub r1: usize,
    pub c1: usize,
    pub r2: usize,
    pub c2: usize,
}

impl MergedRegion {
    pub fn contains(self, tab_idx: usize, r: usize, c: usize) -> bool {
        self.tab_idx == tab_idx && r >= self.r1 && r <= self.r2 && c >= self.c1 && c <= self.c2
    }

    pub fn is_anchor(self, tab_idx: usize, r: usize, c: usize) -> bool {
        self.tab_idx == tab_idx && r == self.r1 && c == self.c1
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CondFormatVisualKind {
    HighlightGreaterThan { threshold: f64, bg: Color, fg: Color },
    HighlightLessThan { threshold: f64, bg: Color, fg: Color },
    ColorScale { low: Color, high: Color },
    DataBar { bar_color: Color },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetCondFormatVisual {
    pub id: u64,
    pub tab_idx: usize,
    pub r1: usize,
    pub c1: usize,
    pub r2: usize,
    pub c2: usize,
    pub kind: CondFormatVisualKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CellCondVisualEval {
    pub bg_override: Option<Color>,
    pub fg_override: Option<Color>,
    pub data_bar_ratio: Option<(f32, Color)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollapseGroup {
    pub start: usize,
    pub end: usize,
    pub collapsed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellHistoryEntry {
    pub tab_idx: usize,
    pub a1: String,
    pub old_raw: String,
    pub new_raw: String,
    pub author: String,
    pub timestamp: String,
}

#[derive(Debug, Clone)]
pub struct SheetSnapshotVersion {
    pub version_id: u64,
    pub label: String,
    pub author: String,
    pub timestamp: String,
    pub sheets: Vec<Worksheet>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteSheetSelection {
    pub client_id: u64,
    pub name: String,
    pub color_hex: String,
    pub tab_idx: usize,
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetExportArtifact {
    pub format: String,
    pub filename: String,
    pub preview: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetSidePanel {
    None,
    Pivot,
    History,
}

#[derive(Debug, Clone)]
pub struct SheetExtrasState {
    // Formula autocomplete
    pub autocomplete_idx: usize,
    pub autocomplete_dismissed: bool,

    // Floating charts, pivot table, sparklines
    pub charts: Vec<FloatingChart>,
    pub next_chart_id: u64,
    pub charts_visible: bool,
    pub pivot_config: PivotConfig,
    pub sparklines: Vec<SheetSparkline>,

    // Merged cells & Conditional Formatting
    pub merged_regions: Vec<MergedRegion>,
    pub cond_rules: Vec<SheetCondFormatVisual>,
    pub next_rule_id: u64,
    pub cond_format_enabled: bool,

    // Column filter popup & sort
    pub filter_popup_col: Option<usize>,
    pub hidden_values_by_col: HashMap<usize, HashSet<String>>,
    pub sort_by_col: Option<(usize, bool)>, // (col, ascending)

    // Row & Column collapse grouping
    pub row_groups: Vec<CollapseGroup>,
    pub col_groups: Vec<CollapseGroup>,

    // Cell history & sheet snapshot restore
    pub cell_history: Vec<CellHistoryEntry>,
    pub sheet_versions: Vec<SheetSnapshotVersion>,
    pub next_version_id: u64,

    // Remote collaborator selections
    pub demo_selections: Vec<RemoteSheetSelection>,

    // Side panel & AI Formula Assistant modal
    pub active_panel: SheetSidePanel,
    pub ai_formula_open: bool,
    pub ai_prompt: String,
    pub ai_formula_result: String,
    pub ai_formula_explain: String,

    // XLSX / CSV Export artifact
    pub last_export: Option<SheetExportArtifact>,
}

impl Default for SheetExtrasState {
    fn default() -> Self {
        Self {
            autocomplete_idx: 0,
            autocomplete_dismissed: false,
            charts: vec![FloatingChart {
                id: 1,
                tab_idx: 0,
                title: "季度核心指标对比".into(),
                kind: ChartKind::Bar,
                label_col: 0,
                value_col: 3,
                start_row: 1,
                end_row: 6,
            }],
            next_chart_id: 2,
            charts_visible: false,
            pivot_config: PivotConfig::default(),
            sparklines: Vec::new(),
            merged_regions: Vec::new(),
            cond_rules: vec![
                SheetCondFormatVisual {
                    id: 1,
                    tab_idx: 0,
                    r1: 1,
                    c1: 3,
                    r2: 12,
                    c2: 3,
                    kind: CondFormatVisualKind::DataBar {
                        bar_color: Color::rgba_u8(20, 86, 240, 0.22),
                    },
                },
                SheetCondFormatVisual {
                    id: 2,
                    tab_idx: 0,
                    r1: 1,
                    c1: 1,
                    r2: 12,
                    c2: 2,
                    kind: CondFormatVisualKind::ColorScale {
                        low: Color::rgba_u8(255, 244, 214, 0.55),
                        high: Color::rgba_u8(0, 180, 42, 0.22),
                    },
                },
            ],
            next_rule_id: 3,
            cond_format_enabled: true,
            filter_popup_col: None,
            hidden_values_by_col: HashMap::new(),
            sort_by_col: None,
            row_groups: Vec::new(),
            col_groups: Vec::new(),
            cell_history: vec![CellHistoryEntry {
                tab_idx: 0,
                a1: "D2".into(),
                old_raw: "=B2*100".into(),
                new_raw: "=B2*C2".into(),
                author: "Kay".into(),
                timestamp: "今天 09:42".into(),
            }],
            sheet_versions: Vec::new(),
            next_version_id: 1,
            demo_selections: Vec::new(),
            active_panel: SheetSidePanel::None,
            ai_formula_open: false,
            ai_prompt: "求 B 列中当 A 列包含订阅时的总和".into(),
            ai_formula_result: "=SUMIF(A2:A10,\"*订阅*\",B2:B10)".into(),
            ai_formula_explain: "使用 SUMIF 按文本通配符条件对 B2:B10 数值列求和。".into(),
            last_export: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Pure computation helpers (Sparklines, Pivot, CondFormat, Filter, AI Formula)
// ---------------------------------------------------------------------------

pub fn parse_sheet_numeric(s: &str) -> Option<f64> {
    let cleaned = s
        .trim()
        .trim_start_matches('¥')
        .trim_start_matches('$')
        .trim_end_matches('%')
        .replace(',', "");
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Extract numeric series from an A1 range (`B2:E2` or `D2:D6`) in `ws`.
pub fn resolve_range_numbers(ws: &Worksheet, range: &str) -> Vec<f64> {
    let clean = range.trim().trim_matches('"');
    let Some((start_s, end_s)) = clean.split_once(':') else {
        return parse_a1(clean)
            .and_then(|(r, c)| ws.get_cell(r, c))
            .and_then(|cell| parse_sheet_numeric(&cell.computed))
            .into_iter()
            .collect();
    };
    let (Some((r1, c1)), Some((r2, c2))) = (parse_a1(start_s), parse_a1(end_s)) else {
        return Vec::new();
    };
    let (r_lo, r_hi) = (r1.min(r2), r1.max(r2));
    let (c_lo, c_hi) = (c1.min(c2), c1.max(c2));
    let mut vals = Vec::new();
    for r in r_lo..=r_hi {
        for c in c_lo..=c_hi {
            if let Some(cell) = ws.get_cell(r, c) {
                if let Some(n) = parse_sheet_numeric(&cell.computed) {
                    vals.push(n);
                }
            }
        }
    }
    vals
}

/// Check whether cell `(r, c)` has an inline sparkline (either via `=SPARKLINE(...)` formula
/// or via configured `sheet_extras.sparklines`) and return `(kind, series)`.
pub fn resolve_cell_sparkline(
    ws: &Worksheet,
    extras: &SheetExtrasState,
    tab_idx: usize,
    r: usize,
    c: usize,
) -> Option<(SparklineKind, Vec<f64>)> {
    if let Some(sp) = extras
        .sparklines
        .iter()
        .find(|s| s.tab_idx == tab_idx && s.row == r && s.col == c)
    {
        let vals = resolve_range_numbers(ws, &sp.source_range);
        if !vals.is_empty() {
            return Some((sp.kind, vals));
        }
    }
    if let Some(cell) = ws.get_cell(r, c) {
        let up = cell.raw.trim().to_ascii_uppercase();
        if let Some(inner) = up
            .strip_prefix("=SPARKLINE(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let mut parts = inner.split(',');
            let range = parts.next().unwrap_or("").trim();
            let kind = if parts
                .next()
                .is_some_and(|p| p.to_ascii_uppercase().contains("LINE"))
            {
                SparklineKind::Line
            } else {
                SparklineKind::Bar
            };
            let vals = resolve_range_numbers(ws, range);
            if !vals.is_empty() {
                return Some((kind, vals));
            }
        }
    }
    None
}

/// Compute a Pivot Table summary from a Worksheet.
pub fn compute_pivot_table(ws: &Worksheet, cfg: &PivotConfig) -> PivotSummary {
    let group_header = ws
        .get_cell(0, cfg.row_col)
        .map(|c| c.computed.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("列 {}", col_index_to_letters(cfg.row_col)));
    let value_header = ws
        .get_cell(0, cfg.value_col)
        .map(|c| c.computed.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("列 {}", col_index_to_letters(cfg.value_col)));

    let mut groups: HashMap<String, (f64, usize)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for r in 1..ws.rows {
        let key = ws
            .get_cell(r, cfg.row_col)
            .map(|c| c.computed.trim().to_string())
            .unwrap_or_default();
        if key.is_empty() || key.contains("合计") || key.contains("总计") {
            continue;
        }
        let val = ws
            .get_cell(r, cfg.value_col)
            .and_then(|c| parse_sheet_numeric(&c.computed))
            .unwrap_or(0.0);
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        let entry = groups.entry(key).or_insert((0.0, 0));
        entry.0 += val;
        entry.1 += 1;
    }

    let mut rows = Vec::with_capacity(order.len());
    let mut grand_sum = 0.0;
    let mut grand_count = 0usize;
    for key in order {
        let (sum, count) = groups[&key];
        grand_sum += sum;
        grand_count += count;
        let value = match cfg.agg {
            PivotAgg::Sum => sum,
            PivotAgg::Avg => {
                if count > 0 {
                    sum / count as f64
                } else {
                    0.0
                }
            }
            PivotAgg::Count => count as f64,
        };
        rows.push(PivotRowResult {
            group_key: key,
            value,
            count,
        });
    }

    let grand_total = match cfg.agg {
        PivotAgg::Sum => grand_sum,
        PivotAgg::Avg => {
            if grand_count > 0 {
                grand_sum / grand_count as f64
            } else {
                0.0
            }
        }
        PivotAgg::Count => grand_count as f64,
    };

    PivotSummary {
        group_header,
        value_header,
        rows,
        grand_total,
    }
}

/// Evaluate conditional formatting visuals (highlight rules, color scale, data bar) for `(r, c)`.
pub fn evaluate_cell_cond_visual(
    ws: &Worksheet,
    extras: &SheetExtrasState,
    tab_idx: usize,
    r: usize,
    c: usize,
) -> Option<CellCondVisualEval> {
    if !extras.cond_format_enabled {
        return None;
    }
    let val = ws
        .get_cell(r, c)
        .and_then(|cell| parse_sheet_numeric(&cell.computed))?;

    let mut out = CellCondVisualEval {
        bg_override: None,
        fg_override: None,
        data_bar_ratio: None,
    };
    let mut matched_any = false;

    for rule in &extras.cond_rules {
        if rule.tab_idx != tab_idx || r < rule.r1 || r > rule.r2 || c < rule.c1 || c > rule.c2 {
            continue;
        }
        match rule.kind {
            CondFormatVisualKind::HighlightGreaterThan { threshold, bg, fg } => {
                if val > threshold {
                    out.bg_override = Some(bg);
                    out.fg_override = Some(fg);
                    matched_any = true;
                }
            }
            CondFormatVisualKind::HighlightLessThan { threshold, bg, fg } => {
                if val < threshold {
                    out.bg_override = Some(bg);
                    out.fg_override = Some(fg);
                    matched_any = true;
                }
            }
            CondFormatVisualKind::ColorScale { low, high } => {
                let (min_v, max_v) = range_min_max(ws, rule.r1, rule.c1, rule.r2, rule.c2);
                let t = if (max_v - min_v).abs() < 1e-9 {
                    0.5
                } else {
                    ((val - min_v) / (max_v - min_v)).clamp(0.0, 1.0) as f32
                };
                out.bg_override = Some(lerp_color(low, high, t));
                matched_any = true;
            }
            CondFormatVisualKind::DataBar { bar_color } => {
                let (_, max_v) = range_min_max(ws, rule.r1, rule.c1, rule.r2, rule.c2);
                let ratio = if max_v > 0.0 {
                    (val / max_v).clamp(0.05, 1.0) as f32
                } else {
                    0.0
                };
                if ratio > 0.0 {
                    out.data_bar_ratio = Some((ratio, bar_color));
                    matched_any = true;
                }
            }
        }
    }

    if matched_any {
        Some(out)
    } else {
        None
    }
}

fn range_min_max(ws: &Worksheet, r1: usize, c1: usize, r2: usize, c2: usize) -> (f64, f64) {
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for r in r1..=r2 {
        for c in c1..=c2 {
            if let Some(n) = ws
                .get_cell(r, c)
                .and_then(|cell| parse_sheet_numeric(&cell.computed))
            {
                if n < min_v {
                    min_v = n;
                }
                if n > max_v {
                    max_v = n;
                }
            }
        }
    }
    if !min_v.is_finite() || !max_v.is_finite() {
        (0.0, 1.0)
    } else {
        (min_v, max_v)
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let u = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * u,
        g: a.g + (b.g - a.g) * u,
        b: a.b + (b.b - a.b) * u,
        a: a.a + (b.a - a.a) * u,
    }
}

/// Compute visible row indices after applying active column filters, sort order, and collapsed row groups.
pub fn compute_visible_rows(ws: &Worksheet, total_rows: usize, extras: &SheetExtrasState) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..total_rows).collect();

    // Hide collapsed row groups (keep group start row visible as the summary/toggle row)
    rows.retain(|&r| {
        !extras
            .row_groups
            .iter()
            .any(|g| g.collapsed && r > g.start && r <= g.end)
    });

    // Apply value filters (never filter out header row 0)
    if !extras.hidden_values_by_col.is_empty() {
        rows.retain(|&r| {
            if r == 0 {
                return true;
            }
            for (&col, hidden_set) in &extras.hidden_values_by_col {
                if hidden_set.is_empty() {
                    continue;
                }
                let val = ws
                    .get_cell(r, col)
                    .map(|cell| cell.computed.trim().to_string())
                    .unwrap_or_default();
                if hidden_set.contains(&val) {
                    return false;
                }
            }
            true
        });
    }

    // Apply column sort on data rows (> 0) that actually have content
    if let Some((sort_col, asc)) = extras.sort_by_col {
        let mut header_part = Vec::new();
        let mut data_part = Vec::new();
        let mut trailing_empty = Vec::new();
        for r in rows {
            if r == 0 {
                header_part.push(r);
            } else if ws.cells.iter().any(|cell| cell.row == r && !cell.computed.trim().is_empty()) {
                data_part.push(r);
            } else {
                trailing_empty.push(r);
            }
        }
        data_part.sort_by(|&a, &b| {
            let sa = ws
                .get_cell(a, sort_col)
                .map(|c| c.computed.as_str())
                .unwrap_or("");
            let sb = ws
                .get_cell(b, sort_col)
                .map(|c| c.computed.as_str())
                .unwrap_or("");
            let ord = match (parse_sheet_numeric(sa), parse_sheet_numeric(sb)) {
                (Some(na), Some(nb)) => na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal),
                _ => sa.cmp(sb),
            };
            if asc { ord } else { ord.reverse() }
        });
        header_part.extend(data_part);
        header_part.extend(trailing_empty);
        rows = header_part;
    }

    rows
}

/// Collect unique values in a column (rows >= 1) for the Column Filter popup.
pub fn unique_column_values(ws: &Worksheet, col: usize) -> Vec<String> {
    let mut set = BTreeSet::new();
    for cell in &ws.cells {
        if cell.col == col && cell.row >= 1 {
            let v = cell.computed.trim().to_string();
            if !v.is_empty() {
                set.insert(v);
            }
        }
    }
    set.into_iter().collect()
}

/// Natural-language-to-formula generator for the AI Formula Assistant modal.
pub fn generate_formula_from_nl(prompt: &str, ws: &Worksheet) -> (String, String) {
    let lower = prompt.to_ascii_lowercase();
    let max_row = ws.rows.max(10);

    // Detect explicit column letters referenced in prompt (e.g. "column B", "A > 10", "B列")
    let mut mentioned_cols: Vec<char> = Vec::new();
    for token in prompt.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 1 {
            if let Some(ch) = token.chars().next() {
                if ('A'..='Z').contains(&ch) && !mentioned_cols.contains(&ch) {
                    mentioned_cols.push(ch);
                }
            }
        }
    }
    let primary_col = mentioned_cols.first().copied().unwrap_or('D');
    let cond_col = mentioned_cols.get(1).copied().unwrap_or('A');

    // Detect numeric threshold like "> 10" or "大于100"
    let threshold = extract_number_after(&lower, &[">=", ">", "<=", "<", "大于", "超过", "高于", "小于"])
        .unwrap_or_else(|| "10".to_string());
    let op = if lower.contains("<=") || lower.contains("小于等于") {
        "<="
    } else if lower.contains('<') || lower.contains("小于") {
        "<"
    } else if lower.contains(">=") || lower.contains("大于等于") {
        ">="
    } else {
        ">"
    };

    if lower.contains("sparkline") || prompt.contains("迷你图") || prompt.contains("趋势图") {
        return (
            "=SPARKLINE(B2:D2)".to_string(),
            "生成当前行 B2:D2 范围的单元格内嵌迷你柱状图。".to_string(),
        );
    }
    if (lower.contains("sum") || prompt.contains("求和") || prompt.contains("总和"))
        && (lower.contains("where")
            || lower.contains("if")
            || prompt.contains("当")
            || prompt.contains("条件")
            || prompt.contains("大于")
            || lower.contains('>'))
    {
        let (sum_c, crit_c) = if mentioned_cols.len() >= 2 {
            (mentioned_cols[0], mentioned_cols[1])
        } else {
            ('B', 'A')
        };
        return (
            format!("=SUMIF({crit_c}2:{crit_c}{max_row},\"{op}{threshold}\",{sum_c}2:{sum_c}{max_row})"),
            format!("使用 SUMIF 对满足 {crit_c} {op} {threshold} 条件的 {sum_c} 列进行条件求和。"),
        );
    }
    if lower.contains("count") || prompt.contains("计数") || prompt.contains("统计") {
        if lower.contains("where") || lower.contains('>') || prompt.contains("大于") {
            return (
                format!("=COUNTIF({primary_col}2:{primary_col}{max_row},\"{op}{threshold}\")"),
                format!("使用 COUNTIF 统计 {primary_col} 列满足 {op}{threshold} 的记录数。"),
            );
        }
        return (
            format!("=COUNTA({primary_col}2:{primary_col}{max_row})"),
            format!("使用 COUNTA 统计 {primary_col} 列非空单元格总数。"),
        );
    }
    if lower.contains("avg") || lower.contains("average") || prompt.contains("平均") || prompt.contains("均值") {
        return (
            format!("=AVERAGE({primary_col}2:{primary_col}{max_row})"),
            format!("使用 AVERAGE 计算 {primary_col}2:{primary_col}{max_row} 的算术平均值。"),
        );
    }
    if lower.contains("max") || prompt.contains("最大") || prompt.contains("最高") {
        return (
            format!("=MAX({primary_col}2:{primary_col}{max_row})"),
            format!("使用 MAX 找出 {primary_col} 列最大值。"),
        );
    }
    if lower.contains("min") || prompt.contains("最小") || prompt.contains("最低") {
        return (
            format!("=MIN({primary_col}2:{primary_col}{max_row})"),
            format!("使用 MIN 找出 {primary_col} 列最小值。"),
        );
    }
    if lower.contains("vlookup") || lower.contains("xlookup") || prompt.contains("查找") || prompt.contains("匹配") {
        return (
            format!("=XLOOKUP(A2,A2:A{max_row},D2:D{max_row},\"未找到\")"),
            "使用 XLOOKUP 根据 A2 键值跨列精确查找并返回对应结果。".to_string(),
        );
    }
    if lower.contains("unique") || prompt.contains("去重") {
        return (
            format!("=UNIQUE({cond_col}2:{cond_col}{max_row})"),
            format!("使用 UNIQUE 提取 {cond_col} 列去重后的唯一项。"),
        );
    }

    (
        format!("=SUM({primary_col}2:{primary_col}{max_row})"),
        format!("默认生成 SUM 公式，汇总 {primary_col}2:{primary_col}{max_row} 数值总和。"),
    )
}

fn extract_number_after(text: &str, markers: &[&str]) -> Option<String> {
    for m in markers {
        if let Some(pos) = text.find(m) {
            let rest = text[pos + m.len()..].trim_start();
            let digits: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !digits.is_empty() {
                return Some(digits);
            }
        }
    }
    None
}

fn peer_to_sheet_selection(peer: &RemotePeer, tab_idx: usize) -> Option<RemoteSheetSelection> {
    let a1 = peer
        .cursor
        .as_ref()
        .and_then(|v| v.get("a1").and_then(|x| x.as_str()));
    let (row, col) = if let Some(a1_str) = a1.and_then(parse_a1) {
        a1_str
    } else if let Some(cur) = &peer.cursor {
        let r = cur.get("row").and_then(|x| x.as_u64())? as usize;
        let c = cur.get("col").and_then(|x| x.as_u64())? as usize;
        (r, c)
    } else {
        return None;
    };
    Some(RemoteSheetSelection {
        client_id: peer.client_id,
        name: if peer.name.is_empty() {
            format!("协作者 {}", peer.client_id)
        } else {
            peer.name.clone()
        },
        color_hex: if peer.color_hex.is_empty() {
            "#00B42A".to_string()
        } else {
            peer.color_hex.clone()
        },
        tab_idx,
        row,
        col,
    })
}

// ---------------------------------------------------------------------------
// 3. Extension methods on `OpenLarkAppView`
// ---------------------------------------------------------------------------

impl OpenLarkAppView {
    pub fn active_sheet_remote_selections(&self) -> Vec<RemoteSheetSelection> {
        let tab_idx = self.active_sheet_tab_idx;
        let mut out: Vec<RemoteSheetSelection> = self
            .sheet_extras
            .demo_selections
            .iter()
            .filter(|s| s.tab_idx == tab_idx)
            .cloned()
            .collect();
        for peer in &self.remote_peers {
            if let Some(sel) = peer_to_sheet_selection(peer, tab_idx) {
                if !out.iter().any(|x| x.client_id == sel.client_id) {
                    out.push(sel);
                }
            }
        }
        out
    }

    pub fn record_sheet_cell_history(
        &mut self,
        tab_idx: usize,
        r: usize,
        c: usize,
        old_raw: String,
        new_raw: String,
    ) {
        if old_raw == new_raw {
            return;
        }
        let a1 = format!("{}{}", col_index_to_letters(c), r + 1);
        self.sheet_extras.cell_history.push(CellHistoryEntry {
            tab_idx,
            a1,
            old_raw,
            new_raw,
            author: self.snapshot.user.name.clone(),
            timestamp: "刚刚".to_string(),
        });
    }

    pub fn capture_sheet_snapshot(&mut self, label: impl Into<String>) -> Option<u64> {
        let wb = self
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
            .or_else(|| self.snapshot.sheets.first())?;
        let id = self.sheet_extras.next_version_id.max(1);
        self.sheet_extras.next_version_id = id + 1;
        self.sheet_extras.sheet_versions.push(SheetSnapshotVersion {
            version_id: id,
            label: label.into(),
            author: self.snapshot.user.name.clone(),
            timestamp: "刚刚".to_string(),
            sheets: wb.sheets.clone(),
        });
        Some(id)
    }

    pub fn restore_sheet_snapshot(&mut self, version_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(ver) = self
            .sheet_extras
            .sheet_versions
            .iter()
            .find(|v| v.version_id == version_id)
            .cloned()
        else {
            return false;
        };
        let wb_idx = self
            .snapshot
            .sheets
            .iter()
            .position(|s| s.doc_id == self.active_sheet_doc_id)
            .or(if self.snapshot.sheets.is_empty() {
                None
            } else {
                Some(0)
            });
        if let Some(wb) = wb_idx.and_then(|i| self.snapshot.sheets.get_mut(i)) {
            wb.sheets = ver.sheets;
            wb.revision += 1;
            self.active_sheet_tab_idx = self
                .active_sheet_tab_idx
                .min(wb.sheets.len().saturating_sub(1));
            self.push_toast(&format!("已恢复表格快照：{}", ver.label), ToastKind::Success, cx);
            return true;
        }
        false
    }

    // ── Merged Cells ─────────────────────────────────────────────────────────

    pub fn toggle_merge_cells(&mut self, r1: usize, c1: usize, r2: usize, c2: usize) -> bool {
        let tab_idx = self.active_sheet_tab_idx;
        let (rl, rh) = (r1.min(r2), r1.max(r2));
        let (cl, ch) = (c1.min(c2), c1.max(c2));
        if let Some(pos) = self
            .sheet_extras
            .merged_regions
            .iter()
            .position(|m| m.contains(tab_idx, rl, cl))
        {
            self.sheet_extras.merged_regions.remove(pos);
            false
        } else {
            self.sheet_extras.merged_regions.push(MergedRegion {
                tab_idx,
                r1: rl,
                c1: cl,
                r2: rh,
                c2: ch,
            });
            true
        }
    }

    pub fn toggle_merge_active_cell(&mut self) -> bool {
        let (r, c) = self.selected_cell;
        self.toggle_merge_cells(r, c, r, c + 1)
    }

    // ── Charts & Sparklines ──────────────────────────────────────────────────

    pub fn add_sheet_chart(&mut self, kind: ChartKind, title: impl Into<String>) -> u64 {
        let id = self.sheet_extras.next_chart_id.max(1);
        self.sheet_extras.next_chart_id = id + 1;
        self.sheet_extras.charts.push(FloatingChart {
            id,
            tab_idx: self.active_sheet_tab_idx,
            title: title.into(),
            kind,
            label_col: 0,
            value_col: 3,
            start_row: 1,
            end_row: 6,
        });
        self.sheet_extras.charts_visible = true;
        id
    }

    pub fn set_cell_sparkline(
        &mut self,
        row: usize,
        col: usize,
        source_range: impl Into<String>,
        kind: SparklineKind,
    ) {
        let tab_idx = self.active_sheet_tab_idx;
        self.sheet_extras
            .sparklines
            .retain(|s| !(s.tab_idx == tab_idx && s.row == row && s.col == col));
        self.sheet_extras.sparklines.push(SheetSparkline {
            tab_idx,
            row,
            col,
            source_range: source_range.into(),
            kind,
        });
    }

    // ── Column Filter & Row/Col Grouping ─────────────────────────────────────

    pub fn toggle_column_filter_value(&mut self, col: usize, val: &str) {
        let entry = self
            .sheet_extras
            .hidden_values_by_col
            .entry(col)
            .or_default();
        if !entry.remove(val) {
            entry.insert(val.to_string());
        }
    }

    pub fn clear_column_filter(&mut self, col: usize) {
        self.sheet_extras.hidden_values_by_col.remove(&col);
        if self.sheet_extras.sort_by_col.is_some_and(|(c, _)| c == col) {
            self.sheet_extras.sort_by_col = None;
        }
    }

    pub fn add_or_toggle_row_group(&mut self, start: usize, end: usize) {
        if let Some(g) = self
            .sheet_extras
            .row_groups
            .iter_mut()
            .find(|g| g.start == start && g.end == end)
        {
            g.collapsed = !g.collapsed;
        } else {
            self.sheet_extras.row_groups.push(CollapseGroup {
                start: start.min(end),
                end: start.max(end),
                collapsed: false,
            });
        }
    }

    pub fn add_or_toggle_col_group(&mut self, start: usize, end: usize) {
        if let Some(g) = self
            .sheet_extras
            .col_groups
            .iter_mut()
            .find(|g| g.start == start && g.end == end)
        {
            g.collapsed = !g.collapsed;
        } else {
            self.sheet_extras.col_groups.push(CollapseGroup {
                start: start.min(end),
                end: start.max(end),
                collapsed: false,
            });
        }
    }

    // ── XLSX / CSV Export & Import (`openlark-ooxml`) ────────────────────────

    pub fn export_active_sheet_csv(&mut self, cx: &mut Context<Self>) -> Result<SheetExportArtifact, String> {
        let wb = self
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
            .or_else(|| self.snapshot.sheets.first())
            .ok_or_else(|| "无活动电子表格".to_string())?;
        let ws = wb
            .sheets
            .get(self.active_sheet_tab_idx)
            .or_else(|| wb.sheets.first())
            .ok_or_else(|| "无活动工作表".to_string())?;
        let max_r = ws.cells.iter().map(|c| c.row + 1).max().unwrap_or(1);
        let max_c = ws.cells.iter().map(|c| c.col + 1).max().unwrap_or(1);
        let mut grid = vec![vec![String::new(); max_c]; max_r];
        for cell in &ws.cells {
            if cell.row < max_r && cell.col < max_c {
                grid[cell.row][cell.col] = cell.computed.clone();
            }
        }
        let csv_str = format_csv(&grid);
        let artifact = SheetExportArtifact {
            format: "CSV".into(),
            filename: format!("{}-{}.csv", wb.title, ws.title),
            preview: csv_str.chars().take(240).collect(),
            bytes: csv_str.into_bytes(),
        };
        self.sheet_extras.last_export = Some(artifact.clone());
        self.push_toast(
            &format!("已导出 CSV（{} 字节）", artifact.bytes.len()),
            ToastKind::Success,
            cx,
        );
        Ok(artifact)
    }

    pub fn export_active_sheet_xlsx(&mut self, cx: &mut Context<Self>) -> Result<SheetExportArtifact, String> {
        let wb = self
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
            .or_else(|| self.snapshot.sheets.first())
            .ok_or_else(|| "无活动电子表格".to_string())?;

        let mut xlsx_sheets = Vec::with_capacity(wb.sheets.len());
        for (ti, ws) in wb.sheets.iter().enumerate() {
            let mut xsheet = XlsxSheet {
                name: ws.title.clone(),
                ..Default::default()
            };
            for cell in &ws.cells {
                let xcell = if cell.raw.starts_with('=') && cell.raw.len() > 1 {
                    let cached = parse_sheet_numeric(&cell.computed)
                        .map(XlsxScalar::Number)
                        .or_else(|| Some(XlsxScalar::String(cell.computed.clone())));
                    XlsxCell::formula(cell.row as u32, cell.col as u32, cell.raw.clone(), cached)
                } else if let Some(n) = parse_sheet_numeric(&cell.raw) {
                    XlsxCell::number(cell.row as u32, cell.col as u32, n)
                } else {
                    XlsxCell::string(cell.row as u32, cell.col as u32, cell.raw.clone())
                };
                xsheet.cells.push(xcell);
            }
            for m in self.sheet_extras.merged_regions.iter().filter(|m| m.tab_idx == ti) {
                xsheet.merges.push(XlsxMerge {
                    top: m.r1 as u32,
                    left: m.c1 as u32,
                    bottom: m.r2 as u32,
                    right: m.c2 as u32,
                });
            }
            xlsx_sheets.push(xsheet);
        }

        let xwb = XlsxWorkbook {
            sheets: xlsx_sheets,
            defined_names: Vec::new(),
        };
        let bytes = write_xlsx(&xwb).map_err(|e| e.to_string())?;
        let artifact = SheetExportArtifact {
            format: "XLSX".into(),
            filename: format!("{}.xlsx", wb.title),
            preview: format!(
                "OOXML XLSX 工作簿 · {} 个工作表 · {} 字节",
                wb.sheets.len(),
                bytes.len()
            ),
            bytes,
        };
        self.sheet_extras.last_export = Some(artifact.clone());
        self.push_toast(
            &format!("已导出 XLSX（{} 字节）", artifact.bytes.len()),
            ToastKind::Success,
            cx,
        );
        Ok(artifact)
    }

    pub fn import_csv_into_active_sheet(&mut self, csv: &str, cx: &mut Context<Self>) -> usize {
        let rows = parse_csv(csv);
        let tab_idx = self.active_sheet_tab_idx;
        let mut cell_count = 0usize;
        let wb_idx = self
            .snapshot
            .sheets
            .iter()
            .position(|s| s.doc_id == self.active_sheet_doc_id)
            .or(if self.snapshot.sheets.is_empty() {
                None
            } else {
                Some(0)
            });
        if let Some(wb) = wb_idx.and_then(|i| self.snapshot.sheets.get_mut(i)) {
            if let Some(ws) = wb.sheets.get_mut(tab_idx) {
                ws.cells.clear();
                ws.rows = rows.len().max(12);
                ws.cols = rows.iter().map(Vec::len).max().unwrap_or(6).max(6);
                for (r, row_vals) in rows.iter().enumerate() {
                    for (c, val) in row_vals.iter().enumerate() {
                        if !val.is_empty() {
                            ws.set_cell_raw(r, c, val.clone());
                            cell_count += 1;
                        }
                    }
                }
                recalculate_worksheet(ws);
            }
            wb.revision += 1;
        }
        self.push_toast(
            &format!("已导入 CSV（{cell_count} 个单元格）"),
            ToastKind::Success,
            cx,
        );
        cell_count
    }

    pub fn import_xlsx_bytes_into_active_sheet(
        &mut self,
        bytes: &[u8],
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let res = read_xlsx(bytes).map_err(|e| e.to_string())?;
        let mut new_sheets = Vec::new();
        let mut total_cells = 0usize;
        for (idx, xs) in res.workbook.sheets.into_iter().enumerate() {
            let mut max_r = 12usize;
            let mut max_c = 6usize;
            let mut cells = Vec::new();
            for c in xs.cells {
                let r = c.row as usize;
                let col = c.col as usize;
                max_r = max_r.max(r + 1);
                max_c = max_c.max(col + 1);
                let raw = if let Some(f) = c.formula {
                    if f.starts_with('=') {
                        f
                    } else {
                        format!("={f}")
                    }
                } else {
                    match c.value {
                        None => String::new(),
                        Some(XlsxScalar::String(s)) => s,
                        Some(XlsxScalar::Number(n)) => {
                            if (n - n.round()).abs() < 1e-9 {
                                format!("{}", n.round() as i64)
                            } else {
                                format!("{n}")
                            }
                        }
                        Some(XlsxScalar::Boolean(b)) => {
                            if b { "TRUE" } else { "FALSE" }.to_string()
                        }
                        Some(XlsxScalar::Error(e)) => e.error,
                    }
                };
                if !raw.is_empty() {
                    let a1 = format!("{}{}", col_index_to_letters(col), r + 1);
                    cells.push(SheetCell {
                        a1,
                        row: r,
                        col,
                        raw,
                        computed: String::new(),
                    });
                    total_cells += 1;
                }
            }
            let mut ws = Worksheet {
                id: (idx + 1) as u64,
                title: xs.name,
                rows: max_r,
                cols: max_c,
                cells,
            };
            recalculate_worksheet(&mut ws);
            new_sheets.push(ws);
        }

        let wb_idx = self
            .snapshot
            .sheets
            .iter()
            .position(|s| s.doc_id == self.active_sheet_doc_id)
            .or(if self.snapshot.sheets.is_empty() {
                None
            } else {
                Some(0)
            });
        if let Some(wb) = wb_idx.and_then(|i| self.snapshot.sheets.get_mut(i)) {
            if !new_sheets.is_empty() {
                wb.sheets = new_sheets;
                wb.revision += 1;
                self.active_sheet_tab_idx = 0;
            }
        }
        self.push_toast(
            &format!("已导入 XLSX（解析 {total_cells} 个单元格）"),
            ToastKind::Success,
            cx,
        );
        Ok(total_cells)
    }

    // ── AI Formula Assistant ─────────────────────────────────────────────────

    pub fn run_ai_formula_prompt(&mut self, prompt: &str) {
        self.sheet_extras.ai_prompt = prompt.to_string();
        if let Some(ws) = self
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
            .or_else(|| self.snapshot.sheets.first())
            .and_then(|wb| wb.sheets.get(self.active_sheet_tab_idx))
        {
            let (formula, explain) = generate_formula_from_nl(prompt, ws);
            self.sheet_extras.ai_formula_result = formula;
            self.sheet_extras.ai_formula_explain = explain;
        }
    }

    pub fn insert_ai_formula_into_active_cell(&mut self, cx: &mut Context<Self>) {
        let formula = self.sheet_extras.ai_formula_result.clone();
        if formula.is_empty() {
            return;
        }
        let (r, c) = self.selected_cell;
        let tab_idx = self.active_sheet_tab_idx;
        let old_raw = self
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
            .and_then(|wb| wb.sheets.get(tab_idx))
            .and_then(|ws| ws.get_cell(r, c))
            .map(|cell| cell.raw.clone())
            .unwrap_or_default();
        self.record_sheet_cell_history(tab_idx, r, c, old_raw, formula.clone());
        self.apply_sheet_formula(&formula, cx);
        let fh = self.formula_input.clone();
        let f_clone = formula.clone();
        cx.update_entity(&fh, |inp, icx| {
            inp.set_value(f_clone);
            icx.notify();
        });
        self.sheet_extras.ai_formula_open = false;
        self.push_toast(&format!("已插入 AI 公式：{formula}"), ToastKind::Success, cx);
    }
}

// ---------------------------------------------------------------------------
// 4. UI Renderers called by `views/sheet.rs`
// ---------------------------------------------------------------------------

/// Secondary power-user toolbar for Spreadsheet:
/// Merge Cells, Conditional Formatting, Charts, Pivot Table, Sparkline, Grouping,
/// Cell History/Snapshots, XLSX/CSV Import & Export, AI Formula Assistant.
pub fn render_sheet_extras_bar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_merge = entity.clone();
    let e_cf = entity.clone();
    let e_chart = entity.clone();
    let e_pivot = entity.clone();
    let e_spark = entity.clone();
    let e_rgrp = entity.clone();
    let e_cgrp = entity.clone();
    let e_hist = entity.clone();
    let e_ai = entity.clone();
    let e_xlsx = entity.clone();
    let e_csv = entity.clone();
    let e_imp_csv = entity.clone();

    let (sel_r, sel_c) = view.selected_cell;
    let is_merged = view
        .sheet_extras
        .merged_regions
        .iter()
        .any(|m| m.contains(view.active_sheet_tab_idx, sel_r, sel_c));

    let left = h_flex()
        .gap(5.0)
        .items_center()
        .flex_wrap()
        .child(sheet_pill_btn(
            "sheet-ex-merge",
            if is_merged { "取消合并" } else { "合并单元格" },
            is_merged,
            theme,
            move |_, app| {
                e_merge.update(app, |this, tcx| {
                    this.toggle_merge_active_cell();
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-cf",
            "条件格式",
            view.sheet_extras.cond_format_enabled,
            theme,
            move |_, app| {
                e_cf.update(app, |this, tcx| {
                    this.sheet_extras.cond_format_enabled = !this.sheet_extras.cond_format_enabled;
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-chart",
            "浮动图表",
            view.sheet_extras.charts_visible,
            theme,
            move |_, app| {
                e_chart.update(app, |this, tcx| {
                    this.sheet_extras.charts_visible = !this.sheet_extras.charts_visible;
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-pivot",
            "数据透视表",
            view.sheet_extras.active_panel == SheetSidePanel::Pivot,
            theme,
            move |_, app| {
                e_pivot.update(app, |this, tcx| {
                    this.sheet_extras.active_panel =
                        if this.sheet_extras.active_panel == SheetSidePanel::Pivot {
                            SheetSidePanel::None
                        } else {
                            SheetSidePanel::Pivot
                        };
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-spark",
            "插入迷你图",
            !view.sheet_extras.sparklines.is_empty(),
            theme,
            move |_, app| {
                e_spark.update(app, |this, tcx| {
                    let (r, c) = this.selected_cell;
                    this.set_cell_sparkline(r, c, "B2:D2", SparklineKind::Bar);
                    this.push_toast("已在当前单元格插入迷你柱状图", ToastKind::Success, tcx);
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-rgrp",
            "行分组",
            !view.sheet_extras.row_groups.is_empty(),
            theme,
            move |_, app| {
                e_rgrp.update(app, |this, tcx| {
                    this.add_or_toggle_row_group(1, 3);
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-cgrp",
            "列分组",
            !view.sheet_extras.col_groups.is_empty(),
            theme,
            move |_, app| {
                e_cgrp.update(app, |this, tcx| {
                    this.add_or_toggle_col_group(1, 2);
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-hist",
            "单元格历史",
            view.sheet_extras.active_panel == SheetSidePanel::History,
            theme,
            move |_, app| {
                e_hist.update(app, |this, tcx| {
                    this.sheet_extras.active_panel =
                        if this.sheet_extras.active_panel == SheetSidePanel::History {
                            SheetSidePanel::None
                        } else {
                            SheetSidePanel::History
                        };
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-ex-ai-fn",
            "AI 公式助手",
            view.sheet_extras.ai_formula_open,
            theme,
            move |_, app| {
                e_ai.update(app, |this, tcx| {
                    this.sheet_extras.ai_formula_open = !this.sheet_extras.ai_formula_open;
                    tcx.notify();
                });
            },
        ));

    let right = h_flex()
        .gap(5.0)
        .items_center()
        .child(sheet_pill_btn(
            "sheet-exp-xlsx",
            "导出 XLSX",
            false,
            theme,
            move |_, app| {
                e_xlsx.update(app, |this, tcx| {
                    let _ = this.export_active_sheet_xlsx(tcx);
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-exp-csv",
            "导出 CSV",
            false,
            theme,
            move |_, app| {
                e_csv.update(app, |this, tcx| {
                    let _ = this.export_active_sheet_csv(tcx);
                    tcx.notify();
                });
            },
        ))
        .child(sheet_pill_btn(
            "sheet-imp-csv",
            "导入 CSV",
            false,
            theme,
            move |_, app| {
                e_imp_csv.update(app, |this, tcx| {
                    let sample = "项目,单价,数量,小计\n企业版订阅,499,12,=B2*C2\n私有化部署,2999,2,=B3*C3";
                    this.import_csv_into_active_sheet(sample, tcx);
                    tcx.notify();
                });
            },
        ));

    h_flex()
        .id("sheet-extras-toolbar")
        .w_full()
        .px(10.0)
        .py(4.0)
        .gap(8.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(left)
        .child(right)
}

/// Formula Bar Autocomplete dropdown panel shown when user types `=...`.
pub fn render_formula_autocomplete_bar(
    raw_formula: &str,
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if view.sheet_extras.autocomplete_dismissed || !raw_formula.trim_start().starts_with('=') {
        return None;
    }
    let matches = match_formula_autocomplete(raw_formula, 7);
    if matches.is_empty() {
        return None;
    }
    let active_idx = view
        .sheet_extras
        .autocomplete_idx
        .min(matches.len().saturating_sub(1));

    let mut box_el = v_flex()
        .id("sheet-formula-autocomplete")
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(3.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.accent)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .child(
                    text(format!(
                        "函数自动补全（共支持 {} 个内置函数 · 点击或按 Tab 插入）",
                        FORMULA_CATALOG.len()
                    ))
                    .size(11.0)
                    .weight(600)
                    .color(theme.kit.accent),
                ),
        );

    for (i, spec) in matches.into_iter().enumerate() {
        let is_cur = i == active_idx;
        let fn_name = spec.name;
        let raw_owned = raw_formula.to_string();
        let e_pick = entity.clone();
        box_el = box_el.child(
            h_flex()
                .id(("sheet-fn-ac", i))
                .w_full()
                .px(8.0)
                .py(4.0)
                .gap(10.0)
                .items_center()
                .justify_between()
                .rounded(4.0)
                .bg(if is_cur {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, win, app| {
                    let next_formula = apply_formula_autocomplete(&raw_owned, fn_name);
                    e_pick.update(app, |this, tcx| {
                        let fh = this.formula_input.clone();
                        let val_clone = next_formula.clone();
                        tcx.update_entity(&fh, |inp, icx| {
                            inp.set_value(val_clone);
                            icx.notify();
                        });
                        if this.sheet_editing_cell.is_some() {
                            this.sheet_edit_buf = next_formula;
                            this.sheet_edit_caret = this.sheet_edit_buf.len();
                        }
                        this.sheet_extras.autocomplete_idx = 0;
                        win.focus(&this.sheet_grid_focus);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(
                            text(spec.name)
                                .size(12.0)
                                .weight(700)
                                .color(theme.kit.accent),
                        )
                        .child(
                            text(spec.signature)
                                .size(11.5)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(spec.description)
                                .size(11.0)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            div()
                                .px(5.0)
                                .py(1.0)
                                .rounded(3.0)
                                .bg(theme.canvas_bg)
                                .child(
                                    text(spec.category)
                                        .size(10.0)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                ),
        );
    }

    Some(box_el)
}

/// Inline cell Sparkline mini-chart rendered inside a spreadsheet grid cell.
pub fn render_inline_sparkline(kind: SparklineKind, values: &[f64], theme: OpenLarkTheme) -> Div {
    let max_v = values
        .iter()
        .copied()
        .fold(0.0_f64, |acc, v| acc.max(v.abs()))
        .max(1.0);
    let mut row = h_flex()
        .id("sheet-inline-sparkline")
        .w_full()
        .h(20.0)
        .gap(2.0)
        .items_end()
        .justify_center();
    for &v in values.iter().take(12) {
        let h = ((v.abs() / max_v) as f32 * 16.0).clamp(3.0, 18.0);
        let col = if v < 0.0 {
            theme.kit.destructive
        } else if kind == SparklineKind::Line {
            theme.peer_2
        } else {
            theme.kit.accent
        };
        row = row.child(
            div()
                .w(if kind == SparklineKind::Line { 4.0 } else { 6.0 })
                .h(h)
                .rounded(if kind == SparklineKind::Line { 99.0 } else { 1.5 })
                .bg(col),
        );
    }
    row
}

/// Interactive Floating Chart overlay panel (Bar / Line / Pie) synced live to worksheet ranges.
pub fn render_floating_charts_overlay(
    view: &OpenLarkAppView,
    ws: &Worksheet,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if !view.sheet_extras.charts_visible {
        return None;
    }
    let chart = view
        .sheet_extras
        .charts
        .iter()
        .find(|c| c.tab_idx == view.active_sheet_tab_idx)
        .or_else(|| view.sheet_extras.charts.first())?;
    let cid = chart.id;

    let mut points: Vec<(String, f64)> = Vec::new();
    for r in chart.start_row..=chart.end_row {
        let label = ws
            .get_cell(r, chart.label_col)
            .map(|c| c.computed.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("行 {}", r + 1));
        if let Some(val) = ws
            .get_cell(r, chart.value_col)
            .and_then(|c| parse_sheet_numeric(&c.computed))
        {
            points.push((label, val));
        }
    }
    if points.is_empty() {
        points = vec![
            ("Q1".into(), 120.0),
            ("Q2".into(), 185.0),
            ("Q3".into(), 240.0),
            ("Q4".into(), 310.0),
        ];
    }
    let max_v = points
        .iter()
        .map(|(_, v)| v.abs())
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let total_v: f64 = points.iter().map(|(_, v)| v.abs()).sum::<f64>().max(1.0);

    let palette = [
        theme.kit.accent,
        theme.peer_2,
        theme.peer_3,
        theme.peer_1,
        Color::rgb_u8(128, 70, 243),
    ];

    let e_bar = entity.clone();
    let e_line = entity.clone();
    let e_pie = entity.clone();
    let e_close = entity;

    let mut card = v_flex()
        .id("sheet-floating-chart-card")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(icons::sheet_color(14.0))
                        .child(
                            text(format!("{} · {}", chart.title, chart.kind.label()))
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .child(sheet_pill_btn(
                            "chart-kind-bar",
                            "柱状图",
                            chart.kind == ChartKind::Bar,
                            theme,
                            move |_, app| {
                                e_bar.update(app, |this, tcx| {
                                    if let Some(ch) =
                                        this.sheet_extras.charts.iter_mut().find(|c| c.id == cid)
                                    {
                                        ch.kind = ChartKind::Bar;
                                    }
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(sheet_pill_btn(
                            "chart-kind-line",
                            "折线图",
                            chart.kind == ChartKind::Line,
                            theme,
                            move |_, app| {
                                e_line.update(app, |this, tcx| {
                                    if let Some(ch) =
                                        this.sheet_extras.charts.iter_mut().find(|c| c.id == cid)
                                    {
                                        ch.kind = ChartKind::Line;
                                    }
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(sheet_pill_btn(
                            "chart-kind-pie",
                            "饼图",
                            chart.kind == ChartKind::Pie,
                            theme,
                            move |_, app| {
                                e_pie.update(app, |this, tcx| {
                                    if let Some(ch) =
                                        this.sheet_extras.charts.iter_mut().find(|c| c.id == cid)
                                    {
                                        ch.kind = ChartKind::Pie;
                                    }
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(icons::icon_button(
                            "chart-close",
                            icons::close(12.0, theme.kit.text_muted),
                            22.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_close.update(app, |this, tcx| {
                                    this.sheet_extras.charts_visible = false;
                                    tcx.notify();
                                });
                            },
                        )),
                ),
        );

    match chart.kind {
        ChartKind::Bar | ChartKind::Line => {
            let mut plot = h_flex()
                .w_full()
                .h(92.0)
                .px(10.0)
                .py(6.0)
                .gap(12.0)
                .items_end()
                .rounded(6.0)
                .bg(theme.sidebar_bg);
            for (i, (label, val)) in points.iter().enumerate() {
                let h = ((val.abs() / max_v) as f32 * 56.0).clamp(8.0, 58.0);
                let col = palette[i % palette.len()];
                plot = plot.child(
                    v_flex()
                        .flex_1()
                        .items_center()
                        .gap(3.0)
                        .child(
                            text(format!("{val:.0}"))
                                .size(10.0)
                                .color(theme.kit.text_secondary),
                        )
                        .child(if chart.kind == ChartKind::Bar {
                            div().w(24.0).h(h).rounded(3.0).bg(col)
                        } else {
                            v_flex()
                                .items_center()
                                .child(div().w(8.0).h(8.0).rounded(99.0).bg(col))
                                .child(div().w(2.0).h((h - 8.0).max(4.0)).bg(col))
                        })
                        .child(
                            text(label.chars().take(8).collect::<String>())
                                .size(10.5)
                                .color(theme.kit.text_muted),
                        ),
                );
            }
            card = card.child(plot);
        }
        ChartKind::Pie => {
            let mut seg_bar = h_flex()
                .w_full()
                .h(22.0)
                .rounded(6.0)
                .overflow_hidden()
                .gap(1.0);
            let mut legend = h_flex().w_full().gap(12.0).flex_wrap();
            for (i, (label, val)) in points.iter().enumerate() {
                let pct = (val.abs() / total_v * 100.0).round() as u32;
                let w = ((val.abs() / total_v) as f32 * 480.0).max(16.0);
                let col = palette[i % palette.len()];
                seg_bar = seg_bar.child(div().w(w).h_full().bg(col));
                legend = legend.child(
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .child(div().w(8.0).h(8.0).rounded(99.0).bg(col))
                        .child(
                            text(format!("{label}: {pct}%"))
                                .size(11.0)
                                .color(theme.kit.text_secondary),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .w_full()
                    .p(10.0)
                    .gap(8.0)
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .child(seg_bar)
                    .child(legend),
            );
        }
    }

    Some(card)
}

/// Column Filter Popup bar allowing unique-value checkboxes + Sort A-Z/Z-A + Clear.
pub fn render_column_filter_popup(
    view: &OpenLarkAppView,
    ws: &Worksheet,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    let col = view.sheet_extras.filter_popup_col?;
    let col_letter = col_index_to_letters(col);
    let uniques = unique_column_values(ws, col);
    let hidden = view.sheet_extras.hidden_values_by_col.get(&col);

    let e_asc = entity.clone();
    let e_desc = entity.clone();
    let e_clr = entity.clone();
    let e_close = entity.clone();

    let mut vals_row = h_flex().w_full().gap(6.0).flex_wrap();
    for (vi, val) in uniques.iter().enumerate() {
        let checked = !hidden.is_some_and(|set| set.contains(val));
        let val_owned = val.clone();
        let e_chk = entity.clone();
        vals_row = vals_row.child(
            h_flex()
                .id(("sheet-flt-val", vi))
                .h(24.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(4.0)
                .bg(if checked {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if checked {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_chk.update(app, |this, tcx| {
                        this.toggle_column_filter_value(col, &val_owned);
                        tcx.notify();
                    });
                })
                .child(icons::todo_box(
                    checked,
                    12.0,
                    theme.kit.accent,
                    theme.kit.border_strong,
                ))
                .child(text(val.clone()).size(11.5).color(theme.kit.text_primary)),
        );
    }

    Some(
        v_flex()
            .id("sheet-col-filter-popup")
            .w_full()
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .bg(theme.callout_bg)
            .border_1()
            .border_color(theme.callout_border)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        text(format!("列 {col_letter} 筛选与排序"))
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.accent),
                    )
                    .child(
                        h_flex()
                            .gap(5.0)
                            .items_center()
                            .child(sheet_pill_btn(
                                "sheet-flt-asc",
                                "升序 A→Z",
                                view.sheet_extras.sort_by_col == Some((col, true)),
                                theme,
                                move |_, app| {
                                    e_asc.update(app, |this, tcx| {
                                        this.sheet_extras.sort_by_col = Some((col, true));
                                        tcx.notify();
                                    });
                                },
                            ))
                            .child(sheet_pill_btn(
                                "sheet-flt-desc",
                                "降序 Z→A",
                                view.sheet_extras.sort_by_col == Some((col, false)),
                                theme,
                                move |_, app| {
                                    e_desc.update(app, |this, tcx| {
                                        this.sheet_extras.sort_by_col = Some((col, false));
                                        tcx.notify();
                                    });
                                },
                            ))
                            .child(sheet_pill_btn(
                                "sheet-flt-clear",
                                "清除筛选",
                                false,
                                theme,
                                move |_, app| {
                                    e_clr.update(app, |this, tcx| {
                                        this.clear_column_filter(col);
                                        tcx.notify();
                                    });
                                },
                            ))
                            .child(icons::icon_button(
                                "sheet-flt-close",
                                icons::close(12.0, theme.kit.text_muted),
                                22.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_close.update(app, |this, tcx| {
                                        this.sheet_extras.filter_popup_col = None;
                                        tcx.notify();
                                    });
                                },
                            )),
                    ),
            )
            .child(vals_row),
    )
}

/// Right-hand drawer for Pivot Table summary or Cell History + Sheet Snapshot Restore.
pub fn render_sheet_side_panel(
    view: &OpenLarkAppView,
    ws: &Worksheet,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if view.sheet_extras.active_panel == SheetSidePanel::None {
        return None;
    }
    let e_close = entity.clone();
    let title = match view.sheet_extras.active_panel {
        SheetSidePanel::Pivot => "数据透视表 (Pivot Table)",
        SheetSidePanel::History => "单元格编辑历史与版本恢复",
        SheetSidePanel::None => "",
    };

    let mut panel = v_flex()
        .id("sheet-extra-side-panel")
        .w(310.0)
        .h_full()
        .p(12.0)
        .gap(10.0)
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(title)
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "sheet-side-close",
                    icons::close(13.0, theme.kit.text_muted),
                    22.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.sheet_extras.active_panel = SheetSidePanel::None;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    match view.sheet_extras.active_panel {
        SheetSidePanel::Pivot => {
            let summary = compute_pivot_table(ws, &view.sheet_extras.pivot_config);
            let e_sum = entity.clone();
            let e_avg = entity.clone();
            let e_cnt = entity.clone();
            panel = panel
                .child(
                    h_flex()
                        .gap(5.0)
                        .child(sheet_pill_btn(
                            "pivot-agg-sum",
                            "SUM",
                            view.sheet_extras.pivot_config.agg == PivotAgg::Sum,
                            theme,
                            move |_, app| {
                                e_sum.update(app, |this, tcx| {
                                    this.sheet_extras.pivot_config.agg = PivotAgg::Sum;
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(sheet_pill_btn(
                            "pivot-agg-avg",
                            "AVG",
                            view.sheet_extras.pivot_config.agg == PivotAgg::Avg,
                            theme,
                            move |_, app| {
                                e_avg.update(app, |this, tcx| {
                                    this.sheet_extras.pivot_config.agg = PivotAgg::Avg;
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(sheet_pill_btn(
                            "pivot-agg-cnt",
                            "COUNT",
                            view.sheet_extras.pivot_config.agg == PivotAgg::Count,
                            theme,
                            move |_, app| {
                                e_cnt.update(app, |this, tcx| {
                                    this.sheet_extras.pivot_config.agg = PivotAgg::Count;
                                    tcx.notify();
                                });
                            },
                        )),
                )
                .child(
                    h_flex()
                        .w_full()
                        .px(8.0)
                        .py(6.0)
                        .rounded(4.0)
                        .bg(theme.sidebar_bg)
                        .justify_between()
                        .child(
                            text(summary.group_header)
                                .size(11.5)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            text(format!(
                                "{} ({})",
                                summary.value_header,
                                view.sheet_extras.pivot_config.agg.label()
                            ))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.accent),
                        ),
                );
            for (i, row) in summary.rows.iter().enumerate() {
                panel = panel.child(
                    h_flex()
                        .id(("pivot-row", i))
                        .w_full()
                        .px(8.0)
                        .py(5.0)
                        .justify_between()
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(row.group_key.clone())
                                .size(12.0)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("{:.2}", row.value))
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                );
            }
            panel = panel.child(
                h_flex()
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .rounded(5.0)
                    .bg(theme.active_bg)
                    .justify_between()
                    .child(text("总计").size(12.0).weight(700).color(theme.kit.accent))
                    .child(
                        text(format!("{:.2}", summary.grand_total))
                            .size(12.5)
                            .weight(700)
                            .color(theme.kit.accent),
                    ),
            );
        }

        SheetSidePanel::History => {
            let (sel_r, sel_c) = view.selected_cell;
            let active_a1 = format!("{}{}", col_index_to_letters(sel_c), sel_r + 1);
            let e_snap = entity.clone();

            panel = panel
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!("当前单元格 {active_a1} 变更记录"))
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(sheet_pill_btn(
                            "sheet-snap-save",
                            "+ 保存快照",
                            false,
                            theme,
                            move |_, app| {
                                e_snap.update(app, |this, tcx| {
                                    let n = this.sheet_extras.sheet_versions.len() + 1;
                                    this.capture_sheet_snapshot(format!("表格快照 v{n}"));
                                    this.push_toast("已保存工作表版本快照", ToastKind::Success, tcx);
                                    tcx.notify();
                                });
                            },
                        )),
                );

            let cell_entries: Vec<&CellHistoryEntry> = view
                .sheet_extras
                .cell_history
                .iter()
                .filter(|h| h.tab_idx == view.active_sheet_tab_idx)
                .rev()
                .take(8)
                .collect();
            if cell_entries.is_empty() {
                panel = panel.child(
                    text("暂无单元格编辑历史").size(11.5).color(theme.kit.text_muted),
                );
            } else {
                for (hi, h) in cell_entries.into_iter().enumerate() {
                    panel = panel.child(
                        v_flex()
                            .id(("sheet-hist-entry", hi))
                            .w_full()
                            .p(7.0)
                            .gap(2.0)
                            .rounded(5.0)
                            .bg(theme.sidebar_bg)
                            .child(
                                text(format!("{} · {} · {}", h.a1, h.author, h.timestamp))
                                    .size(11.0)
                                    .weight(600)
                                    .color(theme.kit.accent),
                            )
                            .child(
                                text(format!("{}  →  {}", h.old_raw, h.new_raw))
                                    .size(11.5)
                                    .color(theme.kit.text_primary),
                            ),
                    );
                }
            }

            panel = panel
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(
                    text(format!("工作表快照 ({})", view.sheet_extras.sheet_versions.len()))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                );

            for (vi, ver) in view.sheet_extras.sheet_versions.iter().enumerate() {
                let vid = ver.version_id;
                let e_res = entity.clone();
                panel = panel.child(
                    h_flex()
                        .id(("sheet-ver-row", vi))
                        .w_full()
                        .p(7.0)
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .justify_between()
                        .items_center()
                        .child(
                            v_flex()
                                .gap(2.0)
                                .child(
                                    text(ver.label.clone())
                                        .size(11.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(format!("{} · {}", ver.author, ver.timestamp))
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(
                            Button::new(("sheet-ver-restore", vi), "恢复")
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_res.update(app, |this, tcx| {
                                        this.restore_sheet_snapshot(vid, tcx);
                                        tcx.notify();
                                    });
                                }),
                        ),
                );
            }
        }

        SheetSidePanel::None => {}
    }

    Some(panel)
}

/// AI Formula Assistant modal bar with preset prompts, generated formula, and 1-click insert.
pub fn render_ai_formula_modal(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if !view.sheet_extras.ai_formula_open {
        return None;
    }
    let presets = [
        "sum column B where A > 10",
        "计算 D 列平均值",
        "统计大于 100 的数量",
        "生成 B2:D2 迷你趋势图",
    ];
    let e_insert = entity.clone();
    let e_close = entity.clone();

    let mut chips = h_flex().w_full().gap(6.0).flex_wrap();
    for (pi, &p) in presets.iter().enumerate() {
        let e_p = entity.clone();
        chips = chips.child(sheet_pill_btn(
            ("ai-fn-preset", pi),
            p,
            view.sheet_extras.ai_prompt == p,
            theme,
            move |_, app| {
                e_p.update(app, |this, tcx| {
                    this.run_ai_formula_prompt(p);
                    tcx.notify();
                });
            },
        ));
    }

    Some(
        v_flex()
            .id("sheet-ai-formula-modal")
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(8.0)
            .bg(theme.callout_bg)
            .border_1()
            .border_color(theme.kit.accent)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(icons::sparkles(14.0, theme.kit.accent))
                            .child(
                                text("AI 公式助手 · 自然语言一键生成表格公式")
                                    .size(12.5)
                                    .weight(600)
                                    .color(theme.kit.accent),
                            ),
                    )
                    .child(icons::icon_button(
                        "ai-fn-close",
                        icons::close(12.0, theme.kit.text_muted),
                        22.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_close.update(app, |this, tcx| {
                                this.sheet_extras.ai_formula_open = false;
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(chips)
            .child(
                h_flex()
                    .w_full()
                    .p(8.0)
                    .gap(10.0)
                    .rounded(6.0)
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .justify_between()
                    .items_center()
                    .child(
                        v_flex()
                            .gap(2.0)
                            .child(
                                text(view.sheet_extras.ai_formula_result.clone())
                                    .size(13.0)
                                    .weight(700)
                                    .color(theme.kit.accent),
                            )
                            .child(
                                text(view.sheet_extras.ai_formula_explain.clone())
                                    .size(11.0)
                                    .color(theme.kit.text_secondary),
                            ),
                    )
                    .child(
                        Button::new("ai-fn-insert-btn", "插入当前单元格")
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_insert.update(app, |this, tcx| {
                                    this.insert_ai_formula_into_active_cell(tcx);
                                    tcx.notify();
                                });
                            }),
                    ),
            ),
    )
}

/// Render colored peer selection border & name tag for a remote collaborator on cell `(r, c)`.
pub fn render_remote_cell_badge(
    sel: &RemoteSheetSelection,
    theme: OpenLarkTheme,
) -> (Color, Div) {
    let col = parse_hex_color(&sel.color_hex, theme.peer_2);
    let badge = div()
        .id(("sheet-remote-peer-tag", sel.client_id as usize))
        .absolute()
        .right(1.0)
        .top(1.0)
        .px(4.0)
        .py(0.5)
        .rounded(2.0)
        .bg(col)
        .child(
            text(sel.name.clone())
                .size(9.0)
                .weight(600)
                .color(Color::WHITE),
        );
    (col, badge)
}

fn sheet_pill_btn(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .h(22.0)
        .px(7.0)
        .items_center()
        .rounded(4.0)
        .bg(if active {
            theme.active_bg
        } else {
            theme.canvas_bg
        })
        .border_1()
        .border_color(if active {
            theme.kit.accent
        } else {
            theme.kit.border
        })
        .cursor_pointer()
        .hover(move |s| s.bg(if active { theme.active_bg } else { theme.hover_bg }))
        .on_click(move |_, win, app| on_click(win, app))
        .child(
            text(label)
                .size(11.0)
                .weight(if active { 600 } else { 500 })
                .color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_secondary
                }),
        )
}
