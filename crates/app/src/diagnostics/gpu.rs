//! What dinorex uses of the graphics card, from what its driver says of our open files. The ones
//! of AMD says all of it, others a part, and the one of NVIDIA nothing.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    /// The time that the card worked for dinorex.
    pub worked: Option<Duration>,
    /// Bytes of the memory of the card.
    pub memory: Option<u64>,
    /// How busy the card is with every program, in percent. Only AMD says it.
    pub busy: Option<u32>,
}

/// The memory of the card itself, as the drivers name it.
const MEMORY: [&str; 3] = ["drm-memory-vram", "drm-resident-vram", "drm-resident-local"];

/// One use of the card.
#[derive(Debug, PartialEq)]
struct Client {
    id: String,
    device: String,
    worked: Option<Duration>,
    memory: Option<u64>,
}

impl Gpu {
    pub fn read() -> Option<Self> {
        let files = std::fs::read_dir("/proc/self/fdinfo").ok()?;
        let texts = files.flatten();
        let texts = texts.filter_map(|file| std::fs::read_to_string(file.path()).ok());
        // Several files can be of the same use.
        let clients: HashMap<_, _> = texts
            .filter_map(|text| client(&text))
            .map(|client| (client.id.clone(), client))
            .collect();
        let most = clients.values().max_by_key(|client| client.worked)?;
        let ours = clients.values().filter(|it| it.device == most.device);
        let folder = Path::new("/sys/bus/pci/devices").join(&most.device);
        let busy = std::fs::read_to_string(folder.join("gpu_busy_percent")).ok();
        Some(Self {
            // Nothing at all is not a sum of 0.
            worked: ours.clone().filter_map(|it| it.worked).reduce(|a, b| a + b),
            memory: ours.filter_map(|it| it.memory).reduce(|a, b| a + b),
            busy: busy.and_then(|busy| busy.trim().parse().ok()),
        })
    }
}

fn client(text: &str) -> Option<Client> {
    let (mut id, mut device) = (None, None);
    let (mut worked, mut memory) = (None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key == "drm-client-id" {
            id = Some(value.to_owned());
        } else if key == "drm-pdev" {
            device = Some(value.to_owned());
        } else if MEMORY.iter().any(|name| key.starts_with(name)) {
            // A driver can say it under two names.
            memory = memory.max(bytes(value));
        } else if let Some(time) = value.strip_suffix(" ns")
            && key.starts_with("drm-engine-")
        {
            let time = Duration::from_nanos(time.parse().unwrap_or_default());
            worked = Some(worked.unwrap_or_default() + time);
        }
    }
    Some(Client {
        id: id?,
        device: device?,
        worked,
        memory,
    })
}

fn bytes(value: &str) -> Option<u64> {
    let (number, unit) = value.split_once(' ').unwrap_or((value, ""));
    let number: u64 = number.parse().ok()?;
    Some(match unit {
        "KiB" => number << 10,
        "MiB" => number << 20,
        _ => number,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_the_driver_are_read() {
        let text = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t7\ndrm-pdev:\t0000:03:00.0\n\
                    drm-memory-vram:\t2 KiB\ndrm-engine-gfx:\t1500 ns\ndrm-engine-compute:\t500 ns\n";
        let expected = Client {
            id: "7".into(),
            device: "0000:03:00.0".into(),
            worked: Some(Duration::from_nanos(2000)),
            memory: Some(2048),
        };
        assert_eq!(client(text), Some(expected));
        assert_eq!(client("pos:\t0\nflags:\t02\n"), None);
        // A driver that counts in another way.
        let text = "drm-client-id:\t7\ndrm-pdev:\t0000:03:00.0\ndrm-cycles-rcs:\t28\n";
        let other = client(text).unwrap();
        assert_eq!((other.worked, other.memory), (None, None));
    }
}
