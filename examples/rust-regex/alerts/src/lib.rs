use regex::bytes::RegexSet;

pub fn alert_lines(log: &[u8]) -> u32 {
    let alerts = RegexSet::new([r"^ERROR ", r"(?-u:^WARN .*\btimeout\b)"]).unwrap();
    let count = log
        .split(|&byte| byte == b'\n')
        .filter(|line| alerts.is_match(line))
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}
