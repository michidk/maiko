use super::*;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};

struct Memory(File);
impl Memory {
    fn read<const N: usize>(&mut self, address: u64) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        self.0.seek(SeekFrom::Start(address))?;
        self.0
            .read_exact(&mut bytes)
            .with_context(|| format!("Short guest read at {address:08x}"))?;
        Ok(bytes)
    }
    fn word(&mut self, address: u64) -> Result<u32> {
        Ok(u32::from_le_bytes(self.read(address)?))
    }
    fn short(&mut self, address: u64) -> Result<u16> {
        Ok(u16::from_le_bytes(self.read(address)?))
    }
}
fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
fn position(data: &[u8]) -> [i32; 3] {
    [0xcb, 0xcf, 0xd3].map(|i| word(data, i) as i32)
}

pub(super) struct Book {
    path: PathBuf,
    addresses: HashMap<String, u64>,
    base: u64,
}

impl Book {
    pub fn new(pid: u32, symbols: &Path) -> Result<Self> {
        let mut addresses = HashMap::new();
        for line in fs::read_to_string(symbols)?.lines() {
            if let [address, _, label] = line.split_whitespace().collect::<Vec<_>>().as_slice() {
                addresses.insert(label.to_string(), u64::from_str_radix(address, 16)?);
            }
        }
        let proc = PathBuf::from(format!("/proc/{pid}"));
        let mut book = Self {
            path: proc.join("mem"),
            addresses,
            base: 0,
        };
        if book.addresses.contains_key("pointer_offset") {
            // LLasm uses guest offsets. Resolve the PIE load bias separately.
            let executable = proc.join("exe").canonicalize()?;
            let mut header = [0; 18];
            File::open(&executable)?.read_exact(&mut header)?;
            ensure!(
                &header[..4] == b"\x7fELF",
                "Offset probe requires native ELF"
            );
            if header[16..] == [3, 0] {
                let maps = fs::read_to_string(proc.join("maps"))?;
                let mapping = maps
                    .lines()
                    .find(|line| {
                        line.split_whitespace().nth(2) == Some("00000000")
                            && line.ends_with(executable.to_string_lossy().as_ref())
                    })
                    .context("Missing translated ELF mapping")?;
                let bias = u64::from_str_radix(mapping.split('-').next().unwrap(), 16)?;
                ensure!(bias != 0, "Invalid ELF mapping");
                for value in book.addresses.values_mut() {
                    *value += bias;
                }
            }
            let start = Instant::now();
            let offset = book.address("pointer_offset")?;
            while book.base == 0 {
                if let Ok(bytes) = book.memory()?.read(offset) {
                    book.base = u64::from_le_bytes(bytes);
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(20),
                    "Guest offset arena has not initialized"
                );
                if book.base == 0 {
                    pause(20);
                }
            }
        }
        for label in ["loc_1A824C", "loc_1F9D84", "loc_1A6577"] {
            book.address(label)?;
        }
        Ok(book)
    }
    fn address(&self, label: &str) -> Result<u64> {
        self.addresses
            .get(label)
            .copied()
            .with_context(|| format!("Missing symbol {label}"))
    }
    fn pointer(&self, value: u32) -> u64 {
        if value == 0 {
            0
        } else {
            self.base + u64::from(value)
        }
    }
    fn memory(&self) -> Result<Memory> {
        Ok(Memory(File::open(&self.path)?))
    }
    pub fn ready(&self) -> Result<bool> {
        // Reopen on every attempt since Wine may still be mapping the image.
        let mut mem = self.memory()?;
        Ok(mem.word(self.address("loc_1A824C")?)? == 30
            && mem.read::<1>(self.address("loc_1F9D84")?)?[0] & 1 == 0)
    }
    pub fn entry(&self, continue_item: bool) -> Result<(i32, bool)> {
        let mut mem = self.memory()?;
        let page = self.address("loc_1A6577")?;
        let mut item = self.pointer(mem.word(page + if continue_item { 0x104 } else { 0x100 })?);
        if continue_item {
            for _ in 0..5 {
                ensure!(item != 0, "Original main-page entry missing");
                item = self.pointer(mem.word(item + 0x31)?);
            }
        }
        ensure!(item != 0, "Original selection missing");
        Ok((
            mem.word(item + 4)? as i32,
            mem.read::<1>(item + 12)?[0] & 8 != 0,
        ))
    }
    pub fn available(&self) -> Result<bool> {
        let (action, grayed) = self.entry(true)?;
        ensure!(action == -1, "Unexpected Continue action");
        Ok(!grayed)
    }
    pub fn lockout(&self) -> Result<u16> {
        self.memory()?.short(self.address("loc_1A391E")?)
    }
    pub fn snapshot(&self) -> Result<Value> {
        let mut mem = self.memory()?;
        let selected = self.pointer(mem.word(self.address("loc_1A3865")?)?);
        let mut actor = self.pointer(mem.word(self.address("loc_1A37AE")?)?);
        let mut visited = HashSet::new();
        let mut actors = vec![];
        while actor != 0 {
            ensure!(
                visited.len() < 8192 && visited.insert(actor),
                "Cyclic or oversized actor list"
            );
            let data = mem.read::<0x276>(actor)?;
            let combat = self.pointer(word(&data, 0x23b));
            if combat != 0 {
                let attrs = mem.read::<121>(self.pointer(word(&data, 0x272)))?;
                let record = mem.read::<0x18e>(combat)?;
                let anim = self.pointer(word(&data, 0x247));
                let animation = (anim != 0).then(|| mem.short(anim)).transpose()?;
                actors.push(json!({"actor":format!("{actor:#x}"),"selected":actor==selected,
                    "position":position(&data),"heading":word(&data,0x124),"health":attrs[3],
                    "protected":attrs[97],"invulnerable":attrs[120],"lifecycle":data[0x1de],
                    "animation":animation,"action":word(&record,0x38) as i32,"combat_flags":record[0x18d]}));
            }
            actor = self.pointer(word(&data, 4));
        }
        Ok(
            json!({"actors":actors,"selected":format!("{selected:#x}"),"actor_count":visited.len(),
            "ui_mode":mem.word(self.address("loc_1A824C")?)?,"startup_remaining":mem.word(self.address("loc_1A4624")?)?}),
        )
    }
    pub fn state(&self) -> Result<Value> {
        let mut mem = self.memory()?;
        let actor = self.pointer(mem.word(self.address("loc_1A3865")?)?);
        if actor == 0 {
            return Ok(Value::Null);
        }
        let data = mem.read::<0x276>(actor)?;
        let anim = self.pointer(word(&data, 0x247));
        let attrs = self.pointer(word(&data, 0x272));
        let group = (anim != 0).then(|| mem.short(anim)).transpose()?;
        let health = if attrs != 0 {
            Some(mem.read::<1>(attrs + 3)?[0])
        } else {
            None
        };
        let mut timing = json!({});
        for label in [
            "loc_1A4620",
            "rg_tick_delta",
            "loc_1EEC48",
            "loc_1EEC54",
            "loc_1A4624",
        ] {
            if let Some(address) = self.addresses.get(label) {
                timing[label] = json!(mem.word(*address)?);
            }
        }
        Ok(
            json!({"actor":format!("{actor:#x}"),"position":position(&data),"animation_group":group,"health":health,
            "ui_mode":mem.word(self.address("loc_1A824C")?)?,"motion":&data[0x1b1..0x1b4],
            "fall_origin":word(&data,0x1c2) as i32,"fall_timer":data[0x1c6],"timing":timing,
            "jump_key":mem.short(self.address("keyboard_state")?+2*0x39)?}),
        )
    }
    pub fn movie(&self) -> Result<Value> {
        let mut mem = self.memory()?;
        let pointer = self.pointer(mem.word(self.address("loc_1FA7B4")?)?);
        let mut data = json!({"handle":pointer});
        for (key, label) in [
            ("sample_starts", "starts"),
            ("nonzero_frames", "nonzero"),
            ("stream_buffers", "stream_buffers"),
            ("stream_nonzero", "stream_nonzero"),
            ("stream_mixed", "stream_mixed"),
            ("stream_underrun", "stream_underrun"),
        ] {
            data[key] = json!(u64::from_le_bytes(
                mem.read(self.address(&format!("rg_audio_{label}"))?)?
            ));
        }
        if pointer != 0 {
            for (key, offset) in [
                ("width", 4),
                ("height", 8),
                ("frames", 12),
                ("frame", 0x374),
                ("audio_track", 0x444),
            ] {
                data[key] = json!(mem.word(pointer + offset)?);
            }
        }
        Ok(data)
    }
}

// loc_AFF9C briefly clears bit zero between page updates. loc_AC073 accepts
// input only once it stays clear throughout the camera/page turn.
pub(super) fn wait_ready(
    timeout: Duration,
    mut running: impl FnMut() -> Result<bool>,
    mut read: impl FnMut() -> Result<bool>,
) -> Result<()> {
    let start = Instant::now();
    let mut since = None;
    while start.elapsed() < timeout {
        ensure!(running()?, "Game ended before original book became ready");
        if read().unwrap_or(false) {
            if since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(300) {
                return Ok(());
            }
        } else {
            since = None;
        }
        pause(20);
    }
    bail!("Original book input gate timed out")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_unmapped_image_recovers() -> Result<()> {
        let mut reads = 0;
        wait_ready(
            Duration::from_secs(1),
            || Ok(true),
            || {
                reads += 1;
                ensure!(reads > 2, "Unmapped");
                Ok(true)
            },
        )?;
        assert!(reads > 2);
        Ok(())
    }
    #[test]
    fn unmapped_image_times_out() {
        assert!(
            wait_ready(Duration::from_millis(50), || Ok(true), || bail!("Unmapped"))
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
    }
    #[test]
    fn exited_process_reported() {
        assert!(
            wait_ready(Duration::from_secs(1), || Ok(false), || Ok(true))
                .unwrap_err()
                .to_string()
                .contains("Game ended")
        );
    }
    #[test]
    fn short_read_never_ready() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        fs::write(file.path(), [30])?;
        let book = Book {
            path: file.path().into(),
            base: 0,
            addresses: HashMap::from([("loc_1A824C".into(), 0), ("loc_1F9D84".into(), 4)]),
        };
        assert!(book.ready().is_err());
        assert!(wait_ready(Duration::from_millis(50), || Ok(true), || book.ready()).is_err());
        Ok(())
    }
}
