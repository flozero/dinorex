//! What dinorex uses of the graphics card, from what its driver says of our open files. The ones
//! of AMD and Intel do. The one of NVIDIA says nothing: its lines are then left out.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    /// The time that the card worked for dinorex.
    pub worked: Duration,
    /// Bytes of the memory of the card.
    pub memory: u64,
    /// How busy the card is with every program, in percent. Only AMD says it.
    pub busy: Option<u32>,
}

/// One use of the card.
#[derive(Debug, PartialEq)]
struct Client {
    id: String,
    device: String,
    worked: Duration,
    memory: u64,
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
            worked: ours.clone().map(|client| client.worked).sum(),
            memory: ours.map(|client| client.memory).sum(),
            busy: busy.and_then(|busy| busy.trim().parse().ok()),
        })
    }
}

fn client(text: &str) -> Option<Client> {
    let (mut id, mut device) = (None, None);
    let (mut worked, mut memory) = (Duration::ZERO, 0);
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key == "drm-client-id" {
            id = Some(value.to_owned());
        } else if key == "drm-pdev" {
            device = Some(value.to_owned());
        } else if key == "drm-memory-vram" {
            memory = bytes(value).unwrap_or_default();
        } else if let Some(time) = value.strip_suffix(" ns")
            && key.starts_with("drm-engine-")
        {
            worked += Duration::from_nanos(time.parse().unwrap_or_default());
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
            worked: Duration::from_nanos(2000),
            memory: 2048,
        };
        assert_eq!(client(text), Some(expected));
        assert_eq!(client("pos:\t0\nflags:\t02\n"), None);
    }
}
