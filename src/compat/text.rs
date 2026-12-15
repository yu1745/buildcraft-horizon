//! 与宿主无关的方块提示。数值由调用方按当前世界快照提供。
pub fn pipe(
    kind: &str,
    paint: Option<&str>,
    connections: u32,
    items: u64,
    zh: bool,
) -> Vec<String> {
    let ns = if kind == "forestry_propolis" {
        "buildcraftcompat"
    } else {
        "buildcrafttransport"
    };
    let mut lines = vec![format!("{}: {ns}:{kind}", if zh { "管道" } else { "Pipe" })];
    if let Some(c) = paint {
        lines.push(format!("{}: {c}", if zh { "颜色" } else { "Color" }));
    }
    lines.push(format!(
        "{}: {connections}",
        if zh { "连接数" } else { "Connections" }
    ));
    if items > 0 {
        lines.push(format!(
            "{}: {items}",
            if zh {
                "在途物品"
            } else {
                "Items in transit"
            }
        ));
    }
    lines
}
pub fn engine(
    kind: &str,
    stage: &str,
    heat: &str,
    output: Option<String>,
    powered: bool,
    zh: bool,
) -> Vec<String> {
    let mut lines = if zh {
        vec![
            format!("引擎: {kind}"),
            format!("阶段: {stage}"),
            format!("温度: {heat}"),
        ]
    } else {
        vec![
            format!("Engine: {kind}"),
            format!("Stage: {stage}"),
            format!("Heat: {heat}"),
        ]
    };
    if let Some(out) = output {
        lines.push(format!(
            "{}: {out} MJ/t",
            if zh { "输出" } else { "Output" }
        ));
    }
    lines.push(
        match (zh, powered) {
            (true, true) => "红石: 是",
            (true, false) => "红石: 否",
            (false, true) => "Redstone: Yes",
            _ => "Redstone: No",
        }
        .into(),
    );
    lines
}
#[test]
fn conditional_lines() {
    assert_eq!(
        pipe("forestry_propolis", None, 2, 7, false),
        [
            "Pipe: buildcraftcompat:forestry_propolis",
            "Connections: 2",
            "Items in transit: 7"
        ]
    );
    assert_eq!(
        engine("Stirling", "Blue", "20 °C", None, false, false),
        [
            "Engine: Stirling",
            "Stage: Blue",
            "Heat: 20 °C",
            "Redstone: No"
        ]
    );
    assert_eq!(
        engine("木", "蓝", "20 °C", Some("1".into()), true, true)[3],
        "输出: 1 MJ/t"
    );
}
