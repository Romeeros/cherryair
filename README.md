# CherryAir

CherryAir adalah overlay transparan Windows di bagian atas monitor utama. Kapsul menampilkan CPU dan RAM setiap detik. Klik kapsul atau logo untuk membuka tab Performa, Chat AI, Catatan, dan Musik. Klik jendela lain atau tekan **Esc** untuk meringkas panel. Saat panel terbuka, tombol bulat di kanan atas mengaktifkan mode **logo saja**. Saat mode logo aktif, tombol itu berubah menjadi ikon kapsul untuk mengembalikan mode CPU/RAM. Pilihan mode tersimpan setelah aplikasi ditutup. Menu tray menyediakan aksi **Tampilkan**, **Sembunyikan**, dan **Keluar**.

## Prasyarat

- Windows 10 atau 11 dengan Microsoft Edge WebView2 Runtime.
- Node.js 22.12+ atau 24 beserta npm.
- Rust dengan target MSVC, Visual Studio Build Tools dengan workload **Desktop development with C++**, dan Windows SDK. [Prasyarat Tauri untuk Windows](https://v2.tauri.app/start/prerequisites/)

## Jalankan dari source

```powershell
npm ci
npm run tauri dev
```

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

Klik **Tambah lirik lokal** untuk menempel teks yang kamu punya. Teks bertanda waktu `.lrc`, seperti `[01:23.45]`, mengikuti posisi pemutaran. Lirik tersimpan di komputer untuk judul dan artis tersebut.

## Build dan installer

```powershell
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

Installer NSIS dibuat di `src-tauri\target\release\bundle\nsis\`. Untuk membuat executable saja, gunakan `npm run tauri build -- --no-bundle`.
