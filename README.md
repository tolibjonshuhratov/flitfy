# Flitfy

Trackpad bilan ovoz, ekran yorug'ligi, klaviatura chirog'i va qo'shiqlarni boshqaradigan Mac va Windows dasturi.

| Papka | Nima |
|---|---|
| `core/` | Umumiy mantiq: sozlamalar va harakatni aniqlash (testlari bilan) |
| `app/` | Dastur (Tauri). `src/platform/mac.rs`, `win.rs` tizim qismlari, `ui/` oynalar |
| `site/` | Sayt, yig'ish kerak emas |
| `.github/workflows/build.yml` | Mac va Windows o'rnatuvchilarini yig'adi, saytni GitHub Pages'ga chiqaradi |

## Yig'ish

Rust va Node kerak. Har bir tizim o'zida yig'iladi:

```bash
cargo test -p flitfy-core
cd app && npx @tauri-apps/cli@2 build
```

GitHub'da: Settings, Pages, Source: GitHub Actions. Keyin `main`ga har bir push o'rnatuvchilar va saytni yangilaydi.

`site/pad.js` va `site/pad.css` `app/ui/` dagi fayllarning nusxasi.

## Cheklovlar

- **Mac**: Accessibility ruxsati kerak. Barmoq joyi, ekran va klaviatura chirog'i Apple'ning yopiq (hujjatlanmagan) kutubxonalari orqali olinadi, shuning uchun App Store'ga qo'yib bo'lmaydi va yangi macOS chiqqanda tekshirish kerak.
- **Windows**: precision touchpad kerak. Klaviatura chirog'i faqat ayrim ASUS va Lenovo noutbuklarida. Administrator huquqi bilan ochilgan oyna oldinda turganda tugmalar ko'rinmaydi.
- O'rnatuvchilar imzolanmagan: birinchi ochishda ogohlantirish chiqadi. Imzolash uchun Apple Developer hisobi va Windows sertifikati kerak.

## Linuxda sinash

`cargo run -p flitfy` tizim o'rniga soxta qurilma ishlatadi, buyruqlar standart kirishdan: `mods 2`, `touch 0.9 0.5`, `lift`, `mods 0`.
