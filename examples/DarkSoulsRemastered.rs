//! Udawana gra do testów trackera: ten sam wzorzec w pamięci, własne okno.
//! Polecenia na wejściu: `bit <przesunięcie> <maska>`, `unbit <przesunięcie> <maska>`,
//! `deaths <n>`, `time <ms>`, `player <0|1>`, `menu`, `load`, `quit`.
//! `--seconds N` zamyka po N sekundach, `--top` trzyma okno nad innymi.
#![allow(non_snake_case)]

use std::io::{BufRead, Write};
use std::ptr::{addr_of, addr_of_mut, null};

static mut CODE: [u8; 18] = [
    0x48, 0x8B, 0x0D, 0, 0, 0, 0, 0x99, 0x33, 0xC2, 0x45, 0x33, 0xC0, 0x2B, 0xC2, 0x8D, 0x50, 0xF6,
];
static mut POINTER: u64 = 0;
// Wzorce licznika: dane gry (śmierci, czas) i świat postaci (czy gracz jest wczytany).
static mut DATA_CODE: [u8; 20] = [0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x05, 0xF3, 0x0F, 0x58, 0x80, 0xAC, 0, 0, 0];
static mut DATA: u64 = 0;
static mut WORLD_CODE: [u8; 33] = [
    0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x8B, 0x48, 0x68, 0x48, 0x85, 0xC9, 0x0F, 0x84, 1, 2, 3, 4, 0x48, 0x39, 0x5E, 0x10,
    0x0F, 0x84, 1, 2, 3, 4, 0x48, 0, 0,
];
static mut WORLD: u64 = 0;

/// Wpisuje w instrukcję `mov rax,[rip+x]` adres zmiennej.
unsafe fn aim(code: *mut u8, target: *const u64) {
    let displacement = (target as i64 - (code as i64 + 7)) as i32;
    // SAFETY: kod ma co najmniej 7 bajtów.
    unsafe {
        for (i, b) in displacement.to_le_bytes().into_iter().enumerate() {
            code.add(3 + i).write_volatile(b);
        }
        std::hint::black_box(code.read_volatile());
    }
}

#[repr(C)]
struct Message {
    window: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, instance: isize, param: *const u8) -> isize;
    fn ShowWindow(window: isize, how: i32) -> i32;
    fn SetWindowPos(window: isize, after: isize, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn GetMessageW(message: *mut Message, window: isize, first: u32, last: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn main() {
    let flags: &'static mut [u32] = Box::leak(vec![0u32; (0x11300 + 18 * 0x500) / 4].into_boxed_slice());
    let holder: &'static mut u64 = Box::leak(Box::new(flags.as_ptr() as u64));
    // SAFETY: statyczne dane zapisujemy raz, zanim ktokolwiek je przeczyta.
    unsafe {
        POINTER = holder as *const u64 as u64;
        let displacement = (addr_of!(POINTER) as i64 - (addr_of!(CODE) as i64 + 7)) as i32;
        let code = addr_of_mut!(CODE) as *mut u8;
        for (i, b) in displacement.to_le_bytes().into_iter().enumerate() {
            code.add(3 + i).write_volatile(b);
        }
        std::hint::black_box(code.read_volatile());
    }
    let data: &'static mut [u32] = Box::leak(vec![0u32; 0x100 / 4].into_boxed_slice());
    let world: &'static mut [u64] = Box::leak(vec![0u64; 0x80 / 8].into_boxed_slice());
    world[0x68 / 8] = 1;
    let data_at = data.as_mut_ptr() as usize;
    let player_at = &mut world[0x68 / 8] as *mut u64 as usize;
    // SAFETY: jak wyżej, statyczne dane zapisane raz przed czytaniem.
    unsafe {
        DATA = data_at as u64;
        WORLD = world.as_ptr() as u64;
        aim(addr_of_mut!(DATA_CODE) as *mut u8, addr_of!(DATA));
        aim(addr_of_mut!(WORLD_CODE) as *mut u8, addr_of!(WORLD));
    }

    let args: Vec<String> = std::env::args().collect();
    if let Some(seconds) = args.iter().position(|a| a == "--seconds").and_then(|i| args[i + 1].parse().ok()) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            std::process::exit(0);
        });
    }

    let (flags_at, holder_at) = (flags.as_mut_ptr() as usize, holder as *mut u64 as usize);
    let count = flags.len();
    std::thread::spawn(move || {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "ready");
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let words: Vec<&str> = line.split(' ').collect();
            // SAFETY: piszemy w obrębie własnych, nigdy nie zwalnianych buforów.
            unsafe {
                match words[0] {
                    "bit" => {
                        let (offset, mask): (usize, u32) = (words[1].parse().unwrap(), words[2].parse().unwrap());
                        assert!(offset / 4 < count);
                        let word = (flags_at as *mut u32).add(offset / 4);
                        word.write_volatile(word.read_volatile() | mask);
                    }
                    "unbit" => {
                        let (offset, mask): (usize, u32) = (words[1].parse().unwrap(), words[2].parse().unwrap());
                        assert!(offset / 4 < count);
                        let word = (flags_at as *mut u32).add(offset / 4);
                        word.write_volatile(word.read_volatile() & !mask);
                    }
                    "deaths" => ((data_at + 0x98) as *mut u32).write_volatile(words[1].parse().unwrap()),
                    "time" => ((data_at + 0xA4) as *mut u32).write_volatile(words[1].parse().unwrap()),
                    "player" => (player_at as *mut u64).write_volatile(words[1].parse().unwrap()),
                    "menu" => (holder_at as *mut u64).write_volatile(0),
                    "load" => (holder_at as *mut u64).write_volatile(flags_at as u64),
                    "quit" => std::process::exit(0),
                    _ => {}
                }
            }
            let _ = writeln!(out, "ok");
            let _ = out.flush();
        }
    });

    let (class, title) = (wide("STATIC"), wide("DARK SOULS (udawana gra do testu)"));
    // SAFETY: poprawne, zakończone zerem napisy; zwykła pętla komunikatów.
    unsafe {
        let window = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0x00CF_0000, 120, 90, 1100, 700, 0, 0, 0, null());
        // Bez zabierania fokusu użytkownikowi.
        ShowWindow(window, 4);
        if args.iter().any(|a| a == "--top") {
            SetWindowPos(window, -1, 0, 0, 0, 0, 0x13);
        }
        let mut message: Message = std::mem::zeroed();
        while GetMessageW(&mut message, 0, 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}
