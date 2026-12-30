//! O que o Pi está fazendo agora, para a linha de FPS do painel. Lê o
//! `/proc` e o `/sys` do Linux; no Mac não há nada disso.

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// RAM disponível em bytes, do `/proc/meminfo`.
fn parse_available(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// Frequência atual da CPU em MHz (no Pi, a do núcleo 0).
pub fn cpu_mhz() -> Option<u64> {
    let khz: u64 = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")?.parse().ok()?;
    Some(khz / 1000)
}

pub fn mem_available() -> Option<u64> {
    parse_available(&read("/proc/meminfo")?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_meminfo() {
        let mem = "MemTotal:         921916 kB\nMemFree:  100 kB\nMemAvailable:     612340 kB\n";
        assert_eq!(super::parse_available(mem), Some(612340 * 1024));
    }
}
