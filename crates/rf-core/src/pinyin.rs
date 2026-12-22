//! Pinyin initials for the file list filter (issue 3691): typing `P` also finds the Chinese names whose first
//! syllable starts with p (苹果), typing `PRO` the ones whose next syllables run p, r, o.
//!
//! The table covers the characters in common use, grouped by the first letter of their pinyin; a character that is
//! read more than one way keeps its extra readings in `POLYPHONE`, so 重 finds both zhong and chong. A character
//! outside the table simply does not match by initials, the way it did before.

/// The characters of common use, per pinyin initial. Read together with [`POLYPHONE`], which holds the readings
/// that begin with another letter.
const TABLE: &[(char, &str)] = &[
    ('b', "吧把爸八白百班般板版办半帮包保报北倍本比笔币必边变便标表别宾并病拨伯勃不步部"),
    ('p', "怕排牌派盘旁跑陪配朋批皮疲片骗票品平评凭普铺苹"),
    ('m', "妈马麻码吗买卖麦脉忙猫毛没每美门们迷米密面苗民明名谋某木目母"),
    ('f', "发罚法番凡反饭方房放飞非费分份丰风封夫服福复父付负附富"),
    ('d', "达答打大呆代带待袋单但淡蛋当挡党到道得灯等低地弟第典点电店调爹订定丢东冬懂动都斗豆读度段断堆队对吨多夺躲"),
    ('t', "他她它塔台太谈汤糖堂躺趟掏逃桃淘套特提题体替天田条跳贴铁厅听停通同桶痛偷头投透突图涂土推腿退吞托拖脱"),
    ('n', "拿哪内那奶南难脑呢闹嫩能你年念娘鸟捏您宁牛农弄奴努女暖挪诺"),
    ('l', "拉啦辣来赖兰蓝篮栏懒烂郎狼朗浪劳老乐雷累冷离里理力历立丽利连莲联脸良凉两亮辆辽料列烈猎裂林临灵玲领令流柳龙楼露路驴旅绿乱略轮论罗萝螺落"),
    ('g', "该改盖干甘杆赶感刚钢岗港高糕搞告哥歌格隔个各给根跟更工攻公功供宫共狗构购够姑古谷骨故顾瓜刮挂乖拐怪关观管贯惯光广归规鬼贵滚锅国果过"),
    ('k', "开凯康抗考靠科棵颗壳可克刻客课空口扣哭苦库裤跨块快宽款况亏葵捆困扩括阔"),
    ('h', "哈孩海害含寒喊汗汉航毫好号喝合河核贺黑很狠恨横恒红洪后厚候呼忽湖虎互户护花华化话划怀坏欢环缓换荒黄灰回毁悔汇会绘婚混活火伙货祸获或"),
    ('j', "机鸡积基绩激及级急集几己挤计记际剂季既济继加夹家佳价假架驾尖坚肩间艰监兼检减剪简见件建剑健舰渐践鉴将姜疆讲奖降酱交郊娇骄胶角脚搅叫轿较教接节杰洁结捷届界紧锦仅进近晋尽劲禁京经惊精井景警净竟敬境镜久九酒旧救就居局菊举句巨拒具俱剧据距聚卷决绝军君均菌"),
    ('q', "七妻齐其奇骑棋旗企启岂气汽切亲勤青轻倾清情晴请庆穷丘秋求球区曲驱屈娶圈全权泉拳犬缺却确群"),
    ('x', "西吸希析息悉习席袭洗系戏细虾峡狭下夏先仙鲜闲弦贤咸显险现限线县宪陷相箱乡香响想向象像项消宵萧销小晓孝效些歇协斜写泄谢心信兴星刑醒姓幸性凶兄胸雄修羞秀绣袖锈须虚需许序叙绪续轩宣玄悬旋选雪血寻巡询循迅训讯逊"),
    ('y', "押牙芽雅亚烟延严言岩沿炎研盐颜眼演厌宴艳验燕央秧扬羊阳杨洋养氧样妖腰邀窑谣摇遥药爷也业叶页夜医依仪宜姨移遗疑乙已以蚁椅义亿忆议艺异译易疫益谊意毅因阴音银引饮隐印应英鹰迎盈影映庸永泳涌用优忧悠尤由犹油游友有又右幼于余鱼娱渔愉愚与宇羽雨语玉育狱浴预域欲御寓裕愈誉元员园原圆援缘源远怨院愿约月越跃云匀允孕运韵"),
    ('z', "杂灾栽宰载再在咱暂赞脏遭糟早枣澡灶造则择泽贼怎增扎渣闸眨炸榨摘宅窄债沾盏斩展崭占战站张章涨掌丈招着找照罩遮折哲这浙真针侦珍阵振镇正证政之只汁芝支知织职直值殖止指志制质治中忠终钟种众重州舟周洲轴肘皱骤朱猪珠竹逐主住助注驻著祝筑抓爪专砖转赚装壮状追准桌姿资滋紫字自宗综棕踪总纵走奏租足族祖钻嘴醉尊遵昨左作坐座做"),
    ('c', "擦猜才材财采彩菜参餐残蚕惨灿仓苍舱藏操草侧册测策层叉茶查差拆柴缠产颤昌长场尝常偿厂敞畅唱抄超朝潮吵炒车扯彻尘沉陈趁撑称成呈城诚承乘秤吃池迟持匙尺齿赤翅充冲虫崇抽仇绸愁丑臭出初除厨础楚触川穿传船喘串疮窗床创吹垂锤春纯蠢词瓷慈辞磁此次刺匆聪葱从丛凑粗促窜催脆翠村存寸错"),
    ('s', "撒洒萨塞赛三伞散桑丧扫嫂色森杀沙傻筛晒山删闪陕扇善伤商赏上尚烧少绍蛇舍社设申伸身深什神审肾甚渗生声升绳省圣剩尸失师诗施十石时识实拾食史使始驶士氏世市示事势视试适是收手守首受瘦书叔殊梳舒输熟属鼠术束树数刷耍衰甩帅双水税顺说硕司丝私思斯撕死四寺似饲松宋送搜艘苏俗诉肃素速宿酸蒜算随岁孙损笋缩所索锁"),
    ('r', "然燃染让饶扰绕热人仁忍刃认任扔仍日绒荣容融柔肉如儒乳辱入软锐瑞润若弱"),
    ('w', "挖娃瓦袜外弯湾丸完玩顽晚碗万王网往忘旺望危威微为围违唯维伟伪尾纬委卫未位味胃谓温文纹闻稳问翁窝我卧沃乌无吴五午伍武舞勿物误悟"),
    ('a', "啊阿爱安岸按案暗昂熬傲奥"),
    ('e', "鹅饿而尔耳二恶鳄恩儿"),
    ('o', "哦欧偶藕"),
];

/// The extra readings (every one that does not start with the letter the table gives). 重 reads zhong and chong,
/// 行 xing and hang, so both spellings find them.
const POLYPHONE: &[(char, &str)] = &[
    ('行', "xh"),
    ('长', "cz"),
    ('重', "zc"),
    ('传', "cz"),
    ('弹', "dt"),
    ('藏', "cz"),
    ('曾', "cz"),
    ('宿', "sx"),
    ('省', "sx"),
    ('盛', "sc"),
    ('石', "sd"),
    ('参', "cs"),
    ('单', "ds"),
    ('解', "jx"),
    ('系', "xj"),
    ('奇', "qj"),
    ('强', "qj"),
    ('卡', "kq"),
    ('给', "gj"),
    ('率', "ls"),
    ('会', "hk"),
    ('乐', "ly"),
    ('术', "sz"),
    ('折', "zs"),
    ('恶', "ew"),
    ('便', "bp"),
    ('否', "fp"),
    ('泊', "pb"),
    ('壳', "kq"),
    ('区', "qo"),
    ('吁', "xy"),
    ('遗', "yw"),
];

/// `char` -> its initials, built once from [`TABLE`] and [`POLYPHONE`] and kept sorted for the binary search.
fn initials() -> &'static Vec<(char, &'static [u8])> {
    use std::sync::OnceLock;
    static INITIALS: OnceLock<Vec<(char, &'static [u8])>> = OnceLock::new();
    INITIALS.get_or_init(|| {
        let mut map: Vec<(char, Vec<u8>)> = Vec::new();
        for &(letter, chars) in TABLE {
            for c in chars.chars() {
                slot(&mut map, c).push(letter as u8);
            }
        }
        for &(c, letters) in POLYPHONE {
            for l in letters.bytes() {
                let e = slot(&mut map, c);
                if !e.contains(&l) {
                    e.push(l);
                }
            }
        }
        map.sort_unstable_by_key(|(c, _)| *c);
        // (the table lives for the whole run: leak the built slices once, so the lookup needs no lifetimes)
        map.into_iter().map(|(c, l)| (c, &*Box::leak(l.into_boxed_slice()))).collect()
    })
}

/// The slot of `c` in `map`, added when missing (the table is small and built once, so a linear scan is fine).
fn slot(map: &mut Vec<(char, Vec<u8>)>, c: char) -> &mut Vec<u8> {
    if let Some(i) = map.iter().position(|(k, _)| *k == c) {
        return &mut map[i].1;
    }
    map.push((c, Vec::new()));
    let n = map.len() - 1;
    &mut map[n].1
}

/// The letters `c` can start its pinyin with: one or more for a Han character of the table, none for anything else
/// (a Latin letter or a digit stands for itself during the match, as it already does in the plain name).
fn letters_of(c: char) -> &'static [u8] {
    let v = initials();
    if let Ok(i) = v.binary_search_by_key(&c, |(k, _)| *k) {
        return v[i].1;
    }
    &[]
}

/// Does `folded_needle` occur as the pinyin initials of a run of the name's characters (each Han character
/// contributing one of its readings, every other folded character standing for itself)? The needle is the filter
/// text, folded already.
pub fn contains_initials(name: &str, folded_needle: &str) -> bool {
    let needle = folded_needle.as_bytes();
    if needle.is_empty() {
        return true;
    }
    thread_local! {
        static NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    NAME.with(|buf| {
        let mut buf = buf.borrow_mut();
        buf.clear();
        crate::entry::fold_case_into(name, &mut buf);
        let name: Vec<char> = buf.chars().collect();
        (0..name.len()).any(|start| matches(&name, start, needle, 0))
    })
}

/// From `name[i]`, does the rest of the needle match? A Han character may branch over its readings; the needle is
/// short (a typed filter), so the search backtracks a handful of steps at most.
fn matches(name: &[char], i: usize, needle: &[u8], k: usize) -> bool {
    if k == needle.len() {
        return true;
    }
    if i == name.len() {
        return false;
    }
    let c = name[i];
    let letters = letters_of(c);
    if letters.is_empty() {
        // a character without a reading stands for itself: its UTF-8 bytes must sit in the needle as they are
        let mut buf = [0u8; 4];
        let bytes = c.encode_utf8(&mut buf).as_bytes();
        needle[k..].starts_with(bytes) && matches(name, i + 1, needle, k + bytes.len())
    } else {
        letters.iter().any(|&l| l == needle[k] && matches(name, i + 1, needle, k + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_letter_finds_the_names_whose_first_syllable_starts_with_it() {
        assert!(contains_initials("苹果.txt", "p"));
        assert!(contains_initials("白菜", "b"));
        assert!(!contains_initials("苹果.txt", "q"));
    }

    #[test]
    fn several_letters_follow_the_syllables_in_order() {
        assert!(contains_initials("人民币", "rmb"));
        assert!(contains_initials("照片", "zp"));
        // 苹果 is p,g: "pro" does not run through it
        assert!(!contains_initials("苹果.txt", "pro"));
    }

    #[test]
    fn latin_parts_of_the_name_stand_for_themselves() {
        assert!(contains_initials("photos 苹果", "os"), "a plain Latin run matches as itself");
        assert!(contains_initials("photos苹果", "spg"), "the needle crosses from Latin into Han");
        assert!(contains_initials("photos苹果", "photospg"), "the whole initials line matches from the start");
        assert!(!contains_initials("photos 苹果", "photospgx"));
    }

    #[test]
    fn a_polyphone_matches_under_every_reading() {
        assert!(contains_initials("重庆", "cq"));
        assert!(contains_initials("重庆", "zq"));
        assert!(contains_initials("银行", "yh"));
        assert!(contains_initials("银行", "yx"));
    }

    #[test]
    fn a_needle_with_letters_outside_the_table_finds_nothing() {
        assert!(!contains_initials("苹果", "pz"));
    }
}
