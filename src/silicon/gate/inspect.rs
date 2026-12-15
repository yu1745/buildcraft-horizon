//! 管理员布置性能场景与读回配置。只写语句，不代替 tick、红石、管线或动作执行。
use super::*;

pub fn command(
    h: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    side: &str,
    config: Option<&str>,
) -> Result<String, String> {
    signals::register();
    transport::register();
    let side = util::direction(side).ok_or("面无效")?;
    let name = level.dimension().id(h).ok_or("维度无效")?;
    let mut f = plug::fittings(&name, pos).ok_or("没有管道")?;
    let gate = f.plugs[side].as_mut().ok_or("没有插件")?;
    let v = GATES
        .iter()
        .find(|g| g.id == gate.def.id())
        .ok_or("没有门")?
        .variant_for(&gate.data);
    if let Some(preview) = config.and_then(|s| s.strip_prefix("model/")) {
        if v.0 != 0 || !gate.data.is_empty() {
            return Err("模型预览需要空白基础门".into());
        }
        let model = format!("buildcraftsilicon:block/gate/{preview}_west");
        let index = EXTRA
            .iter()
            .position(|m| m == &model)
            .ok_or("不是额外烘焙状态")?;
        util::put(
            Arc::make_mut(&mut gate.data),
            "preview",
            Tag::Byte(index as i8 + 1),
        );
        plug::store(&name, pos, &f);
        plug::write_one(h, level, &name, pos);
        return Ok(model);
    }
    if let Some(config) = config {
        let mut program = Program::read(v, &st::Nbt::End);
        let (bits, lines) = config.split_once('/').ok_or("需要连接位/触发器=动作")?;
        let bits = bits.parse::<u8>().map_err(|_| "连接位无效")?;
        for (i, b) in program.links.iter_mut().enumerate() {
            *b = bits & (1 << i) != 0;
        }
        for (i, line) in lines.split(';').enumerate() {
            let r = program.rules.get_mut(i).ok_or("槽位越界")?;
            let (t, a) = line.split_once('=').ok_or("缺少等号")?;
            for (text, full) in [(t, &mut r.trigger), (a, &mut r.action)] {
                if text == "-" {
                    continue;
                }
                let (id, face) = if let Some((id, s)) = text.split_once('@') {
                    (id, Some(util::direction(s).ok_or("目标面无效")? as u8))
                } else {
                    (text, None)
                };
                let statement = st::find_statement(id).ok_or("语句不存在")?;
                let value = st::Wrapper::wrap(statement, face).ok_or("面不适用")?;
                if !full.can_set(Some(value)) || statement.class() != full.class {
                    return Err("语句不适用".into());
                }
                full.set(Some(value))
            }
        }
        let Tag::Compound(n) = host::to_tag(&program.write()) else {
            return Err("配置编码失败".into());
        };
        gate.data = keep_variant(&gate.data, n).into();
        plug::store(&name, pos, &f);
        plug::write_one(h, level, &name, pos);
        return Ok("已设置".into());
    }
    let program = read(v, &gate.data);
    let mut out = format!(
        "{} links={} lit={} triggers={} actions={}",
        v.name(),
        program::mask(&program.links),
        util::byte(&gate.data, "lit"),
        util::byte(&gate.data, "triggers") as u8,
        util::byte(&gate.data, "actions") as u8
    );
    for (i, pair) in program.rules.iter().enumerate() {
        for (kind, slot) in [("t", &pair.trigger), ("a", &pair.action)] {
            if let Some(w) = slot.get() {
                out.push_str(&format!(
                    " {kind}{i}={}@{}{:?}",
                    w.id(),
                    w.part,
                    slot.params
                ))
            }
        }
    }
    Ok(out)
}
