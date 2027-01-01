# CherryAir

CherryAir adalah overlay transparan Windows di bagian atas monitor utama. Kapsul menampilkan CPU dan RAM setiap detik. Klik kapsul atau logo untuk membuka tab Performa, Chat AI, Catatan, dan Musik. Klik jendela lain atau tekan **Esc** untuk meringkas panel. Saat panel terbuka, tombol bulat di kanan atas mengaktifkan mode **logo saja**. Saat mode logo aktif, tombol itu berubah menjadi ikon kapsul untuk mengembalikan mode CPU/RAM. Pilihan mode tersimpan setelah aplikasi ditutup. Menu tray menyediakan aksi **Tampilkan**, **Sembunyikan**, dan **Keluar**.

## Setup di Windows

### 1. Pasang prasyarat

- **Windows 10 atau 11** dengan Microsoft Edge WebView2 Runtime. Jika belum terpasang, pilih **Evergreen Bootstrapper**. [Unduh WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section)
- **Git for Windows** untuk clone repo. [Unduh Git](https://git-scm.com/downloads/win)
- **Node.js 24 LTS** beserta npm. Node.js seri 22 mulai versi 22.12 juga bisa dipakai. [Unduh Node.js](https://nodejs.org/en/download) · [Persyaratan Vite 7](https://v7.vite.dev/guide/)
- **Visual Studio Build Tools** dengan pilihan **Desktop development with C++** dan **Windows SDK**. [Prasyarat Tauri untuk Windows](https://v2.tauri.app/start/prerequisites/#microsoft-c-build-tools)
- **Rust stable** melalui Rustup. Gunakan toolchain **MSVC** saat instalasi. Jika Rust sudah terpasang dengan toolchain lain, jalankan `rustup default stable-msvc`. [Pasang Rust](https://www.rust-lang.org/tools/install)

### 2. Clone dan jalankan

Buka PowerShell baru setelah instalasi, lalu jalankan dari folder tempat kamu ingin menyimpan proyek.

```powershell
git clone https://github.com/Romeeros/cherryair.git
cd cherryair
npm.cmd ci
npm.cmd run tauri dev
```

`npm.cmd ci` membuat `node_modules` berdasarkan `package-lock.json`. Build pertama akan mengunduh dependensi Rust dan bisa memakan beberapa menit. Setelah selesai, kapsul CherryAir muncul di bagian atas layar.

Untuk menjalankan lagi, buka PowerShell di folder `cherryair` dan jalankan `npm.cmd run tauri dev`. Performa, Catatan, dan Musik langsung bisa dipakai. Untuk memakai Chat AI, atur penyedianya di bagian berikut.

## Chat AI dan suara

Di **Chat AI → Pengaturan**, pilih penyedia, isi API key jika diperlukan, lalu simpan. Gunakan model bawaan atau ganti dengan model teks yang tersedia untuk akunmu.

| Penyedia | Model bawaan | Persiapan |
| --- | --- | --- |
| OpenAI | `gpt-5.4-mini` | API key dari [OpenAI Platform](https://platform.openai.com/api-keys) |
| Gemini | `gemini-3.5-flash-lite` | API key dari [Google AI Studio](https://aistudio.google.com/app/apikey) |
| Claude | `claude-haiku-5-5` | API key dari [Claude Console](https://console.anthropic.com/settings/keys) |
| Ollama lokal | `qwen2.5:1.5b` | Jalankan Ollama dan unduh model dengan `ollama pull qwen2.5:1.5b`. [Ollama untuk Windows](https://docs.ollama.com/windows) |

Kirim pesan dengan **Enter** atau tekan **Shift+Enter** untuk membuat baris baru. Gunakan tombol berhenti untuk menghentikan jawaban. Setiap penyedia memiliki riwayat dan draf masing-masing selama aplikasi terbuka. API key disimpan terpisah di Windows Credential Manager. Penyedia aktif dan pilihan model disimpan bersama pengaturan lokal di `%LOCALAPPDATA%\id.cherryair.desktop\cherryair.sqlite3`.

Dikte tersedia saat OpenAI atau Gemini dipilih. Klik mikrofon untuk mulai dan klik lagi untuk berhenti. Tombol **Kirim rekaman** menampilkan nama penyedia yang akan memproses rekaman. Edit transkrip di kolom pesan sebelum mengirimnya. **Bacakan** memakai suara bawaan Windows dan tersedia untuk semua penyedia, begitu juga **Simpan ke Catatan**. [Transkripsi OpenAI](https://developers.openai.com/api/docs/guides/speech-to-text) · [Audio Gemini](https://aistudio.google.com/docs/audio)

## Musik

Buka tab **Musik** lalu klik **Spotify Web**, atau masukkan judul lagu dan klik **Cari di Spotify** untuk melihat hasilnya di browser bawaan. Putar lagu dari browser, lalu buka kembali tab **Musik**. CherryAir membaca judul, artis, waktu pemutaran, dan kontrol putar, jeda, serta pindah lagu yang disediakan sesi media Windows. Jika beberapa sesi terdeteksi, pilih pemutar di menu **Sumber media**. Spotify desktop tidak perlu dipasang.

CherryAir menampilkan sampul kalau pemutar mengirimkannya lewat sesi media Windows. Di bagian **Lirik**, klik **Buka di Spotify** untuk kembali ke pemutar yang terdeteksi atau membuka pencarian berdasarkan judul dan artis. Klik ikon mikrofon di pemutar Spotify untuk melihat lirik resmi jika tersedia. [Panduan lirik Spotify](https://support.spotify.com/us/article/lyrics/)

Saat lagu diputar, kapsul ringkas menampilkan sampul, judul, dan satu baris lirik sinkron jika tersedia. Klik kapsul untuk membuka tab Musik. Setelah pemutaran dijeda atau berhenti, CherryAir kembali ke mode logo atau CPU/RAM yang kamu pilih.

Untuk mengikuti lagu secara otomatis di kapsul dan panel Musik, buka file `.lrc` yang kamu punya di Notepad, lalu salin isinya. Pilih **Tambah lirik lokal** untuk lagu yang sedang terdeteksi, tempel teksnya, lalu klik **Simpan lirik**. Baris bertanda waktu seperti `[01:23.45]` mengikuti posisi pemutaran. Lirik tersimpan di komputer untuk judul dan artis tersebut.

## Build dan installer

```powershell
npm.cmd run build
cargo test --manifest-path src-tauri/Cargo.toml
npm.cmd run tauri build
```

Installer NSIS dibuat di `src-tauri\target\release\bundle\nsis\`. Untuk membuat executable saja, gunakan `npm.cmd run tauri build -- --no-bundle`.
