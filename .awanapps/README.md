# .awanapps - Kit Pendaftaran & Integrasi Aplikasi ke Awan Digitals

Folder `.awanapps` adalah kit pendaftaran portabel yang dapat disalin ke **repositori aplikasi apa pun** (mobile, web app, browser extension, desktop app, game, tools).

Kit ini dirancang agar developer atau **AI coding assistant** di proyek tersebut dapat mengekstrak data asli aplikasi secara akurat, mengisi file metadata, memvalidasinya, dan mempermudah proses penggabungan (*merge*) ke repositori utama katalog [Awan Apps](https://apps.awandigitals.com).

> **Kebutuhan:** Node.js 18+ (hanya untuk menjalankan validator). Tidak ada dependensi lain - `npm install` tidak diperlukan.

---

## ⚡ Alur Cepat (Quick Start)

```
[Proyek Aplikasi Lain]                     [Repo awanapps]
      │                                          │
      ├─ 1. Copy folder `.awanapps` ke sini      │
      ├─ 2. Beri prompt ke AI / isi data         │
      ├─ 3. Jalankan `node .awanapps/validate.js`│
      └─────────────────────────────────────────► 4. Merge file & icon ke awanapps
```

1. **Salin** seluruh folder `.awanapps` ini ke root proyek aplikasi Anda.
2. **Berikan instruksi** ke AI Anda menggunakan [Prompt Siap Pakai](#-prompt-siap-pakai-untuk-ai-copy-paste) di bawah (atau isi manual).
3. **Validasi** data dengan menjalankan:
   ```bash
   node .awanapps/validate.js
   ```
   Validator sengaja **gagal (exit 1)** selama masih ada teks placeholder bawaan template - jadi data karangan/setengah jadi tidak akan lolos.
4. **Merge** hasil file ke repo `awanapps` mengikuti [Panduan Merge](#-panduan-merge-ke-repo-awanapps).

---

## 🤖 Prompt Siap Pakai untuk AI (Copy-Paste)

Cukup salin teks di bawah ini dan kirimkan ke AI assistant Anda (Antigravity, Cursor, ChatGPT, Claude, Gemini, Copilot, dll) di repositori proyek Anda:

### 🇮🇩 Prompt Bahasa Indonesia
```markdown
Pelajari codebase proyek ini secara menyeluruh, lalu perbarui file `.awanapps/apps.js` dengan data ASLI dan akurat dari proyek ini:

1. Baca panduan field dan schema pada `.awanapps/apps.js`.
2. Ekstrak data dari package.json / pubspec.yaml / AndroidManifest.xml / manifest.json / README.md / source code fitur utama.
3. Tulis deskripsi, privacy policy, dan how-to-use secara bilingual (Bahasa Indonesia & English). Deskripsi, privacy policy, dan how-to-use ditulis sebagai markdown di dalam `apps.js`, dengan jumlah pasal (`##`) yang sama persis di kedua bahasa.
4. Pastikan privacy policy mencerminkan arsitektur data sesungguhnya (offline/local storage, permission yang diminta, ada/tidaknya backend, analytics, dan iklan).
5. Isi `howToUseUrl: "local"` dan blok `howToUse` HANYA jika kamu memang menulis panduan; kalau tidak, set `howToUseUrl` ke `null` dan jangan tulis `howToUse`.
6. Jangan menyisakan satu pun teks placeholder bawaan template.
7. Jalankan `node .awanapps/validate.js` sampai Total Error = 0.
```

### 🇬🇧 English Prompt
```markdown
Thoroughly examine this project codebase, then update the template file `.awanapps/apps.js` with REAL, accurate data from this project:

1. Review the field schemas and guidelines in `.awanapps/apps.js`.
2. Extract metadata and permissions from package.json / pubspec.yaml / AndroidManifest.xml / manifest.json / README.md / source code.
3. Provide bilingual content (Indonesian and English) for all text fields. The description, privacy policy, and how-to-use are written as markdown inside `apps.js`, with an identical number of `##` sections in both languages.
4. Ensure the privacy policy reflects the actual data handling (local storage, network requests, device permissions, backend, analytics, ads).
5. Set `howToUseUrl: "local"` and add a `howToUse` block ONLY if you actually write the guide; otherwise set `howToUseUrl` to `null` and omit `howToUse`.
6. Leave no template placeholder text behind.
7. Run `node .awanapps/validate.js` until it reports 0 errors.
```

---

## 📂 Struktur File Kit `.awanapps`

| File | Deskripsi |
|---|---|
| [`apps.js`](./apps.js) | Semua data aplikasi dalam satu file: metadata (slug, nama, kategori, label, deskripsi, tautan rilis, dsb), plus privacy policy (`privacyPolicy`, jika `privacyPolicyUrl: "local"`) dan panduan penggunaan (`howToUse`, jika `howToUseUrl: "local"`), keduanya markdown bilingual. |
| [`validate.js`](./validate.js) | Skrip pengujian otomatis mandiri (*zero-dependency*) untuk memverifikasi data. |
| [`package.json`](./package.json) | Menandai folder ini sebagai ESM agar validator jalan di proyek non-Node (Flutter, Android, dll). Tidak perlu di-merge ke repo awanapps. |
| `README.md` | Dokumentasi dan petunjuk teknis kit ini. |

---

## 🔍 Panduan Penggalian Data Proyek untuk AI

Untuk memastikan akurasi data tanpa mengarang (*no hallucination*), AI harus memeriksa file-file berikut sesuai ekosistem proyek:

- **Browser Extension (Chrome / Firefox / Edge)**:
  - `manifest.json`: Periksa `name`, `version`, `description`, `permissions`, `host_permissions`, `icons`.
  - Content script & background service worker: Cek apakah ada komunikasi jaringan atau murni `chrome.storage.local`.
- **Android Native / Kotlin / Java**:
  - `app/build.gradle(.kts)` & `AndroidManifest.xml`: Periksa `applicationId`, `versionName`, daftar `<uses-permission>`.
  - Cek implementasi storage (SharedPreferences, DataStore, Room/SQLite) dan foreground services.
- **Flutter / Dart**:
  - `pubspec.yaml`: Nama, deskripsi, versi, dependensi plugin (camera, geolocator, shared_preferences, hive).
- **React Native / Expo**:
  - `app.json` / `package.json`: Bundle identifier, permissions, konfigurasi plugin.
- **Web App (Vite / Next.js / SvelteKit / Nuxt)**:
  - `package.json`, `index.html`, metadata layout / SEO headers, API routes, dan local storage.
- **Desktop (Tauri / Electron / Flutter Desktop / PyQt)**:
  - `tauri.conf.json` / `package.json` / file konfigurasi rilis build.
- **Asset Visual (Icon)**:
  - Siapkan icon aplikasi format **PNG transparan rasio 1:1** (rekomendasi **512x512 px**) untuk nantinya disalin ke `public/assets/logo/{slug}.png` di repo `awanapps`.
  - Jika icon belum ada, isi `"icon": null` - UI menampilkan kotak fallback berisi huruf inisial nama aplikasi (halaman tetap normal).

---

## 📋 Kamus Data & Nilai Standar

### 1. Kategori (`category`)
Array string, minimal satu, misal `["Productivity"]` atau `["Productivity", "Tools"]` (string tunggal masih ditoleransi, tapi tulis array). Kategori yang sudah dipakai di katalog:

`Utilities` · `Productivity` · `Tools` · `Education` · `Developer Tool` · `Game` · `Design` · `Health` · `Health & Fitness` · `Accounting` · `Finance` · `Social Media` · `Marketing & Sales` · `Video Editor` · `Travel & Local` · `Muslim`

Boleh memakai kategori baru. Badge kategori di UI tampil netral untuk semua nilai, jadi tidak ada CSS yang perlu ditambahkan. Ikon pill filter di beranda diambil dari peta `categoryIcons` di `src/routes/[[lang=lang]]/+page.svelte`. Kategori baru tetap jalan dengan ikon tag cadangan; kalau mau ikon khusus, tambahkan di peta itu.

### 2. Label Platform (`label`)
Array string platform aplikasi (bisa lebih dari satu, misal: `["Extension", "Web App"]`). Nilai yang sudah dipakai:

`Web App` · `Desktop` · `Mobile` · `Extension` · `Game`

Label baru boleh dipakai, badge-nya otomatis tampil netral. Satu-satunya badge berwarna di UI adalah badge harga. Sama untuk ikon filter label, petanya `labelIcons` di file yang sama.

### 3. Opsi Biaya & Akses Login (`pricing` & `is_access_login`)
Field ini opsional dengan nilai default:
- `pricing`:
  - `"free"` *(default)* : **Gratis** - tidak perlu ditulis, otomatis tampil *"Gratis"* / *"Free"*.
  - `"ads"` : **Berisi Iklan** - otomatis tampil *"Berisi Iklan"* / *"Contains Ads"*.
  - `"paid"` : **Berbayar** - otomatis tampil *"Berbayar"* / *"Paid"*.
- `is_access_login`: Tulis `"is_access_login": true` hanya jika memerlukan login/akun. Tanpa akun **tidak perlu ditulis** (otomatis *"Tanpa Login"* / *"No Sign-in"*).

Konsistensi: `pricing: "ads"` harus sejalan dengan penyebutan SDK iklan di `privacyPolicy`, dan `is_access_login: true` harus sejalan dengan penjelasan akun/backend di `privacyPolicy`.

### 4. Mode Kebijakan Privasi & Panduan (`privacyPolicyUrl` & `howToUseUrl`)
Keduanya opsional (default `null`):

| Nilai | `privacyPolicyUrl` | `howToUseUrl` |
|---|---|---|
| `"local"` | Isi dibaca dari field `privacyPolicy` di objek app | Isi dibaca dari field `howToUse` di objek app |
| `"https://..."` | Tombol menuju kebijakan eksternal | Tombol menuju panduan eksternal |
| `null` / tidak ditulis | Halaman `/{slug}/privacy-policy` tetap ada, memakai teks kebijakan generik | Kartu panduan disembunyikan, `/{slug}/how-to-use` jadi 404 & tidak masuk sitemap |

Bentuk `privacyPolicy` dan `howToUse` sama:

```json
{
  "lastUpdated": { "id": "9 September 2026", "en": "September 9, 2026" },
  "content": { "id": "## 1. Judul\n\nIsi...", "en": "## 1. Title\n\nContent..." }
}
```

`content` berupa string markdown per bahasa. Yang didukung: `##` / `###`, **tebal**, *miring*, `kode`, link `[teks](https://...)`, email `[alamat](mailto:alamat)`, list `-` dan `1.`. Beri baris kosong setelah list, kalau tidak baris di bawahnya hilang. Video YouTube (hanya `howToUse`) ditulis `@youtube[ID11KARAKTER]` di barisnya sendiri. Jumlah pasal `##` di `id` dan `en` harus sama.

### 5. Link (`website`, `googlePlay`, `appStore`, `download`, `chromeWebStore`, `mozillaAddOn`, `facebookGroup`, `telegramChannel`, `telegramGroup`)
Semua opsional, harus diawali `https://` atau bernilai `null`. Kartu "Unduh & Akses" hanya muncul jika minimal satu link distribusi terisi; section "Komunitas" hanya muncul jika minimal satu link komunitas terisi.

---

## ✅ Yang Diperiksa `validate.js`

- Format `slug` (kebab-case) dan sisa placeholder pada slug, nama, deskripsi, icon, serta isi `privacyPolicy` / `howToUse`: semuanya **error**.
- Kelengkapan bilingual `id`/`en` pada `name`, `description`, `shortDescription`, dan kesamaan jumlah section EN vs ID.
- Kategori & label: cocok dengan daftar yang sudah dipakai di katalog, atau peringatan bahwa nilainya baru (hanya peringatan, bukan error).
- `icon`: path `/assets/logo/{slug}.png` (nama file diingatkan agar sama dengan slug), URL https, atau `null`.
- `image`: URL https, dan peringatan jika masih memakai placeholder (`placehold.co`).
- Semua link distribusi/komunitas harus `https://`.
- `releaseDate` format `YYYY-MM-DD` dan tidak berada di masa depan.
- `pricing`, `is_access_login`, `privacyPolicyUrl`, `howToUseUrl` sesuai mode yang didukung UI.
- Field yang tidak dikenali `apps.json` → peringatan.
- `privacyPolicy` / `howToUse` (jika url-nya `"local"`): wajib objek `{ lastUpdated, content }`, `content.id` dan `content.en` berupa markdown tidak kosong, jumlah pasal `##` sama di kedua bahasa.
- Jebakan markdown: baris yang menempel di bawah item list (akan hilang), heading `#`, code block, blockquote, dan tabel (tidak didukung): semuanya peringatan. `@youtube[...]` harus berisi tepat 11 karakter ID dan **dilarang** di `privacyPolicy` karena tidak dirender.
- File lama `privacy.js` / `how-to-use.js` yang masih ada di folder kit: peringatan agar dihapus.

Setelah 0 error, validator mencetak checklist merge yang sudah terisi slug aplikasi Anda.

---

## 🚀 Panduan Merge ke Repo `awanapps`

Setelah data di `.awanapps` lolos `node .awanapps/validate.js`, lakukan langkah berikut di repo `awanapps`:

1. **Tambahkan Metadata ke `apps.json`**:
   Buka `apps.json` di root repo `awanapps`, tambahkan objek dari `apps.js` ke dalam array JSON (hapus komentar - `apps.json` adalah JSON murni, bukan JS).
   Blok `privacyPolicy` dan `howToUse` ikut terbawa di objek yang sama, jadi tidak ada file privacy atau how-to-use terpisah yang perlu disalin atau didaftarkan.
2. **Salin Logo / Icon Aplikasi**:
   Simpan icon PNG aplikasi di `public/assets/logo/{slug}.png` (lewati langkah ini jika `icon` bernilai `null` atau URL eksternal).
3. **Uji Tampilan & Build**:
   ```bash
   npm run dev    # Cek halaman /{slug}, /{slug}/privacy-policy, /{slug}/how-to-use
   npm run build  # Pastikan bundle build berhasil tanpa error
   ```
   Sitemap (`/sitemap.xml`) dibuat otomatis dari `apps.json` - tidak ada file yang perlu diedit manual.
4. **Naikkan versi** di `package.json` repo `awanapps` lalu commit & push ke `main` (deploy Vercel berjalan otomatis).

> Folder `.awanapps` **tidak perlu ikut di-merge** ke repo `awanapps` - cukup file hasilnya. Biarkan folder ini tetap ada di repo aplikasi Anda sebagai sumber data saat metadata perlu diperbarui.
