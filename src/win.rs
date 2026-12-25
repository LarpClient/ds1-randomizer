//! Kilka funkcji Windows: czytanie pamięci procesu, okno gry i klawisze.

#![allow(non_snake_case)]

use std::ffi::c_void;

type Handle = isize;

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}

#[repr(C)]
struct ModuleEntry {
    size: u32,
    module_id: u32,
    pid: u32,
    global_usage: u32,
    process_usage: u32,
    base: *const u8,
    base_size: u32,
    module: isize,
    name: [u16; 256],
    path: [u16; 260],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut SystemTime);
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn Module32FirstW(snapshot: Handle, entry: *mut ModuleEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn ReadProcessMemory(process: Handle, address: *const c_void, buffer: *mut c_void, size: usize, read: *mut usize) -> i32;
    fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn CreateMutexW(security: *const c_void, owner: i32, name: *const u16) -> Handle;
    fn GetLastError() -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: isize, subkey: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
}

/// Czas lokalny jako "2026-12-25 17:40".
pub fn local_time() -> String {
    let mut t = SystemTime::default();
    // SAFETY: Windows wypełnia całą strukturę.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)
}

/// Napis z rejestru bieżącego użytkownika; zmienne typu %USERPROFILE% są rozwinięte.
pub fn user_setting(subkey: &str, value: &str) -> Option<String> {
    const CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    let wide16 = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (subkey, value) = (wide16(subkey), wide16(value));
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: napisy kończą się zerem, a Windows zapisuje najwyżej `size` bajtów.
    let status = unsafe {
        RegGetValueW(CURRENT_USER, subkey.as_ptr(), value.as_ptr(), 0x2, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    };
    (status == 0).then(|| wide(&buffer)).filter(|s| !s.is_empty())
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn GetWindowRect(window: Handle, rect: *mut Rect) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    fn SetLayeredWindowAttributes(window: Handle, key: u32, alpha: u8, flags: u32) -> i32;
}

fn wide(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
}

pub fn find_pid(exe: &str) -> Option<u32> {
    // SAFETY: struktura ma ustawiony rozmiar, a uchwyt jest zamykany.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(0x2, 0);
        if snapshot == -1 {
            return None;
        }
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = size_of::<ProcessEntry>() as u32;
        let mut found = None;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            if wide(&entry.exe).eq_ignore_ascii_case(exe) {
                found = Some(entry.pid);
                break;
            }
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        found
    }
}

pub struct Process {
    pub pid: u32,
    handle: Handle,
}

impl Process {
    /// Otwiera proces tylko do czytania.
    pub fn open(exe: &str) -> Option<Process> {
        let pid = find_pid(exe)?;
        // SAFETY: prosimy wyłącznie o odczyt pamięci i informacji.
        let handle = unsafe { OpenProcess(0x0010 | 0x0400, 0, pid) };
        (handle != 0).then_some(Process { pid, handle })
    }

    pub fn running(&self) -> bool {
        let mut code = 0;
        // SAFETY: uchwyt jest ważny do końca życia struktury.
        unsafe { GetExitCodeProcess(self.handle, &mut code) != 0 && code == 259 }
    }

    pub fn read(&self, address: u64, buffer: &mut [u8]) -> bool {
        let mut read = 0;
        // SAFETY: Windows zapisuje najwyżej `buffer.len()` bajtów, a zły adres daje błąd.
        let ok = unsafe {
            ReadProcessMemory(self.handle, address as *const c_void, buffer.as_mut_ptr().cast(), buffer.len(), &mut read)
        };
        ok != 0 && read == buffer.len()
    }

    pub fn read_u64(&self, address: u64) -> Option<u64> {
        let mut b = [0; 8];
        self.read(address, &mut b).then(|| u64::from_le_bytes(b))
    }

    pub fn read_u32(&self, address: u64) -> Option<u32> {
        let mut b = [0; 4];
        self.read(address, &mut b).then(|| u32::from_le_bytes(b))
    }

    /// Adres i zawartość głównego modułu. Strony nie do odczytania zostają zerami.
    pub fn image(&self) -> Option<(u64, Vec<u8>)> {
        // SAFETY: jak wyżej; pierwszy moduł to zawsze plik exe.
        let (base, size) = unsafe {
            let snapshot = CreateToolhelp32Snapshot(0x8 | 0x10, self.pid);
            if snapshot == -1 {
                return None;
            }
            let mut entry: ModuleEntry = std::mem::zeroed();
            entry.size = size_of::<ModuleEntry>() as u32;
            let ok = Module32FirstW(snapshot, &mut entry);
            CloseHandle(snapshot);
            if ok == 0 {
                return None;
            }
            (entry.base as u64, entry.base_size as usize)
        };
        let mut image = vec![0; size];
        for (i, page) in image.chunks_mut(0x1000).enumerate() {
            self.read(base + i as u64 * 0x1000, page);
        }
        Some((base, image))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: uchwyt należy do nas.
        unsafe { CloseHandle(self.handle) };
    }
}

struct Search {
    pid: u32,
    /// Węższe okna to pomocnicze okienka, nie te, których szukamy.
    min_width: i32,
    found: Option<(Handle, Rect)>,
}

unsafe extern "system" fn visit(window: Handle, data: isize) -> i32 {
    // SAFETY: `data` to wskaźnik na `Search` z `window_rect`, żyjący przez całe wyliczanie.
    unsafe {
        let search = &mut *(data as *mut Search);
        let (mut pid, mut rect) = (0, Rect::default());
        GetWindowThreadProcessId(window, &mut pid);
        if pid == search.pid && IsWindowVisible(window) != 0 && GetWindowRect(window, &mut rect) != 0 && rect.right - rect.left > search.min_width {
            search.found = Some((window, rect));
            return 0;
        }
        1
    }
}

/// Główne (widoczne i niemałe) okno procesu.
fn main_window(pid: u32, min_width: i32) -> Option<(Handle, Rect)> {
    let mut search = Search { pid, min_width, found: None };
    // SAFETY: wywołanie zwrotne używa wskaźnika tylko w trakcie `EnumWindows`.
    unsafe { EnumWindows(visit, &mut search as *mut Search as isize) };
    search.found
}

/// Położenie okna procesu na ekranie (w pikselach).
pub fn window_rect(pid: u32) -> Option<Rect> {
    main_window(pid, 300).map(|w| w.1)
}

/// Robi z okna procesu półprzezroczystą nakładkę przepuszczającą kliknięcia.
///
/// Okno z tymi stylami jest niewidoczne, dopóki nie dostanie przezroczystości,
/// dlatego ustawiamy ją sami. `alpha` 0 chowa nakładkę.
pub fn make_overlay(pid: u32, alpha: u8) {
    const EXSTYLE: i32 = -20;
    // warstwowe, przepuszczające klik, bez przejmowania fokusu i bez Alt+Tab
    const WANTED: isize = 0x0008_0000 | 0x0000_0020 | 0x0800_0000 | 0x0000_0080;
    let Some((window, _)) = main_window(pid, 100) else { return };
    // SAFETY: uchwyt pochodzi przed chwilą z wyliczenia okien.
    unsafe {
        let style = GetWindowLongPtrW(window, EXSTYLE);
        if style & WANTED != WANTED {
            SetWindowLongPtrW(window, EXSTYLE, style | WANTED);
        }
        SetLayeredWindowAttributes(window, 0, alpha, 0x2);
    }
}

/// Czy aktywne okno należy do procesu.
pub fn in_front(pid: u32) -> bool {
    let mut other = 0;
    // SAFETY: zwykłe zapytania o aktywne okno.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut other) };
    other == pid
}

/// Aktywne okno (do oddania fokusu po starcie nakładki).
pub fn foreground() -> isize {
    // SAFETY: zwykłe zapytanie.
    unsafe { GetForegroundWindow() }
}

pub fn set_foreground(window: isize) {
    // SAFETY: nieaktualny uchwyt kończy się po prostu błędem.
    unsafe { SetForegroundWindow(window) };
}

/// `false`, gdy inny proces trzyma już tę nazwę. Blokada żyje do końca programu.
pub fn single_instance(name: &str) -> bool {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: napis zakończony zerem; uchwytu celowo nie zamykamy.
    unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) != 0 && GetLastError() != 183 }
}

/// Czy klawisz o kodzie wirtualnym jest teraz wciśnięty.
pub fn key_down(key: i32) -> bool {
    // SAFETY: odczyt stanu klawiatury.
    unsafe { GetAsyncKeyState(key) as u16 & 0x8000 != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_documents_folder() {
        let dir = user_setting(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders", "Personal");
        assert!(std::path::Path::new(&dir.expect("wpis w rejestrze")).is_dir());
        assert_eq!(user_setting("Software\\LarpNieIstnieje", "nic"), None);
    }

    #[test]
    fn reads_own_process() {
        let exe = std::env::current_exe().unwrap();
        let me = Process::open(exe.file_name().unwrap().to_str().unwrap()).expect("własny proces");
        assert!(me.running());
        let value = Box::new(0x1122_3344_5566_7788u64);
        assert_eq!(me.read_u64(&*value as *const u64 as u64), Some(*value));
        assert_eq!(me.read_u64(8), None);
        let (_, image) = me.image().expect("moduł");
        assert_eq!(&image[..2], b"MZ");
    }
}
