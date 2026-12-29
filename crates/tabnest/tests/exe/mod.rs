//! Reads what the compiled program asks Windows for.
#![allow(clippy::unwrap_used, reason = "a panic is a failed test")]

use std::path::PathBuf;

/// Names the exe to check, if it isn't the one that Cargo just built for the tests.
pub const RELEASED: &str = "TABNEST_RELEASED_EXE";

pub fn bytes() -> Vec<u8> {
    let given = std::env::var_os(RELEASED).map(PathBuf::from);
    std::fs::read(given.unwrap_or_else(|| env!("CARGO_BIN_EXE_tabnest").into())).unwrap()
}

/// A 64-bit exe. The numbers below are places in Microsoft's description of the PE format.
pub struct Exe {
    bytes: Vec<u8>,
    header: usize,
}

const IMPORTS: usize = 1;
const LOAD_CONFIG: usize = 10;
const DELAYED_IMPORTS: usize = 13;

impl Exe {
    pub fn new() -> Self {
        let mut exe = Self {
            bytes: bytes(),
            header: 0,
        };
        exe.header = exe.long(0x3C);
        assert_eq!(exe.long(exe.header), 0x4550, "not an exe");
        assert_eq!(exe.short(exe.header + 24), 0x20B, "not 64-bit");
        exe
    }

    fn short(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes.get(at..at + 2).unwrap().try_into().unwrap())
    }

    fn long(&self, at: usize) -> usize {
        let four = self.bytes.get(at..at + 4).unwrap().try_into().unwrap();
        usize::try_from(u32::from_le_bytes(four)).unwrap()
    }

    /// Where in the file something is that has this address in memory.
    fn find(&self, address: usize) -> usize {
        let first = self.header + 24 + usize::from(self.short(self.header + 20));
        let count = usize::from(self.short(self.header + 6));
        let mut sections = (0..count).map(|n| first + n * 40);
        let section = sections
            .find(|s| (self.long(s + 12)..self.long(s + 12) + self.long(s + 16)).contains(&address))
            .unwrap();
        address - self.long(section + 12) + self.long(section + 20)
    }

    fn directory(&self, number: usize) -> Option<usize> {
        let address = self.long(self.header + 24 + 112 + number * 8);
        (address != 0).then(|| self.find(address))
    }

    /// Every DLL that Windows loads for it, in small letters.
    pub fn dlls(&self) -> Vec<String> {
        let mut found = Vec::new();
        for (directory, size, name) in [(IMPORTS, 20, 12), (DELAYED_IMPORTS, 32, 4)] {
            let Some(mut entry) = self.directory(directory) else {
                continue;
            };
            while self.long(entry + name) != 0 {
                let text = self.find(self.long(entry + name));
                let text = self.bytes.get(text..).unwrap().split(|b| *b == 0);
                let text = String::from_utf8_lossy(text.into_iter().next().unwrap()).to_lowercase();
                found.push(text);
                entry += size;
            }
        }
        found
    }

    /// `DependentLoadFlags`: where Windows may look for those DLLs.
    pub fn load_flags(&self) -> u16 {
        self.short(self.directory(LOAD_CONFIG).unwrap() + 78)
    }
}
