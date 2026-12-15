//! 充电台的能量单位与整 FE 舍入。
pub const COST: i64 = 1_000_000;
pub fn demand(capacity: u32, stored: u32) -> i64 {
    i64::from(capacity.saturating_sub(stored).min(i32::MAX as u32)) * COST
}
pub fn available(power: i64) -> u32 {
    (power / COST).clamp(0, i32::MAX as i64) as u32
}
#[test]
fn charge_limits() {
    assert_eq!(available(6_400_000), 6);
    assert_eq!(available(999_999), 0);
    assert_eq!(available(i64::MAX), i32::MAX as u32);
    assert_eq!(demand(32, 33), 0);
    assert_eq!(demand(32, 7), 25_000_000);
}

pub const CRAFT: i64 = 500 * COST;

/// 黑名单先于去重。相同板可以有多种不同费用。
pub fn options<'a>(rows:impl IntoIterator<Item=(&'a str,&'a str,i64)>,denied:impl Fn(&str)->bool)->Vec<(i64,String)> {
    let mut list=rows.into_iter().filter(|(id,key,cost)|!denied(id)&&!key.is_empty()&&*cost>0)
        .map(|(_,key,cost)|(cost,key.to_owned())).collect::<Vec<_>>();
    list.sort();
    list.dedup();
    list.truncate(512);
    list
}

/// 编程选择以页内下标存盘，负数代表取消。越界或损坏的存档不能选中其它板。
pub fn selection(page:i32,slot:i32,count:usize)->Option<usize>{
    if !(0..24).contains(&slot) {return None}
    usize::try_from(page).ok()?.checked_mul(24)?.checked_add(slot as usize).filter(|i|*i<count)
}

/// 计算蓝图中每个物品在材料槽的扣除量，缺料时指出第一个缺少的样品。
pub fn allocate<S>(pattern:&[Option<S>],slots:&[Option<S>],same:impl Fn(&S,&S)->bool,count:impl Fn(&S)->u32)->Result<Vec<u32>,usize>{
    let mut used=vec![0;slots.len()];
    for (i,sample) in pattern.iter().enumerate(){
        let Some(sample)=sample else{continue};
        let Some(j)=slots.iter().enumerate().position(|(j,s)|s.as_ref().is_some_and(|s|same(s,sample)&&used[j]<count(s))) else{return Err(i)};
        used[j]+=1;
    }
    Ok(used)
}

#[test]
fn variants_and_pages(){
    let variants=options([("a","miner",5),("b","miner",5),("c","miner",2),("d","builder",2),("e","picker",1)],|id|matches!(id,"a"|"e"));
    assert_eq!(variants,[(2,"builder".into()),(2,"miner".into()),(5,"miner".into())]);
    assert_eq!(selection(1,1,26),Some(25));
    assert_eq!(selection(1,2,26),None);
    assert_eq!(selection(0,-1,26),None);
}
#[test]
fn chained_materials(){
    let allocate_for=|a:&[Option<(u8,u32)>],b:&[Option<(u8,u32)>]|allocate(a,b,|x,y|x.0==y.0,|x|x.1);
    let wood=Some((1,1));
    let plank=Some((2,1));
    assert_eq!(allocate_for(&[wood],&[None,wood]),Ok(vec![0,1]));
    assert_eq!(allocate_for(&[plank,None,plank],&[plank]),Err(2));
    assert_eq!(allocate_for(&[plank,None,plank],&[Some((2,4))]),Ok(vec![2]));
    assert_eq!(CRAFT*2,1_000_000_000);
}
