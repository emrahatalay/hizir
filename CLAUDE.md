# Hızır: proje notları

IDM benzeri, çapraz platform indirme yöneticisi. Kaynak şartname: `hizir-prompt.md`
(proje dışında), onaylı plan: `docs/PLAN.md`.

## Kurallar

- Paket yöneticisi **bun** (`bun install`, `bun run …`, `bunx`). npm kullanma.
- Kod yorumları ve hata mesajları **İngilizce**; kullanıcıya görünen metinler i18n üzerinden
  (`app/src/lib/i18n/{en,tr}.ts`, Rust tarafı `app/src-tauri/src/i18n.rs`). Yeni metin = iki dile de ekle.
- Arayüz açık ve koyu temayı birlikte destekler: renkleri yalnızca `tokens.css` değişkenleriyle ver.
- Mimari: hexagonal. `hizir-core` I/O bilmez; adaptörler `hizir-infra`'da, bağlama `app/src-tauri/src/composition.rs`'de.
- Arayüz Atomic Design: `atoms → molecules → organisms → templates → pages`.
- Rust tipleri değişince TS tiplerini üret: `cargo test -p hizir-core --features ts`.
- Bitmeden önce: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `app` içinde `bun run check && bun run lint && bun run test`.
- `unsafe` yasak; tek istisna `power.rs` (App Nap), SAFETY yorumuyla.

## Karar günlüğü

| Karar | Neden |
|---|---|
| reqwest `http1_only` | HTTP/2 tüm segmentleri tek TCP bağlantısında çoğullar, paralel bağlantının kazancı kaybolur. |
| Tek yazıcı görevi + `pwrite`, önceden ayırma | Birleştirme adımı yok, disk sırası korunur, bellek dosya boyutundan bağımsız. |
| Merkezi 250 ms tick, kontrol noktası bir sonraki tick'te tek transaction | IPC ve SQLite yükü sabit; snapshot → fsync → persist sırası veri kaybını önler. |
| `release` artık `fetched`'ı sıfırlamıyor; Range'siz yeniden deneme 0'dan başlar | Uçuştaki kuyruğun yeniden talep edilip dosyayı bozması düzeltildi. |
| mimalloc kaldırıldı | Hız kazancı yok, bellek 2,5 kat. |
| Yazma tamponları indirme başına sabit boyutlu havuzdan (128 KiB) | Her flush'ta yeni blok ayırmak belleği parçalıyordu; 16 bağlantıda 38 → 30 MB, hız aynı. `malloc_zone_pressure_relief` denendi, etkisiz. |
| SQLite ayrı thread, WAL + `synchronous=NORMAL`, `user_version` migrasyonları | Async runtime bloklanmaz, basit ve sağlam. |
| `QueueWindow` camelCase | Diğer ayar alanlarıyla tutarlı TS tipleri. |
| Pencere kapatılınca yok edilir, `--hidden` ile yalnızca tepsi | Bellek hedefi (arka planda ≤20 MB, ölçülen 16 MB). Kapatınca tüm WebKit süreçlerinin çıktığı doğrulandı. |
| Listede `will-change` yok, ilerleme çubuğunda geçiş animasyonu yok | Her satır ayrı katman + 250 ms'de bir 200 ms animasyon GPU sürecini sürekli meşgul ediyordu. |
| Tarayıcı köprüsü: native host + 127.0.0.1 TCP + `ipc.json` token (0600) | Platformdan bağımsız, eklenti dışı süreçler ve DNS rebinding istek ekleyemez. |
| Native host lib + bin, protokol orada | Masaüstü uygulaması aynı tipleri kullanır, ayrı protokol crate'i gerekmez. |
| Eklenti kimliği manifestteki `key` ile sabit (`njkdkdnhfapbopeapdcakklgdbpcdnfn`) | Host manifestinin `allowed_origins` listesi önceden yazılabilir. Mağaza kimlikleri `install.rs`'e eklenmeli. |
| Tek eklenti iki tarayıcı ailesi için: `background` hem `service_worker` hem `scripts` içerir | Chrome `service_worker`'ı, Firefox/Zen `scripts`'i kullanır, diğerini yok sayar. Gecko kimliği `hizir@hizir.app`. |
| Firefox/Zen'de indirme `webRequest` blocking ile başlık aşamasında kesilir; Chromium'da `downloads.setUiOptions` | Tarayıcının indirme paneli açılıp "iptal edildi" göstermesin. Chromium MV3'te blocking yok; JS ile tetiklenen indirmeler (blob) tarayıcıda kalır. |
| Gecko host manifesti ayrı (`allowed_extensions`), Mozilla klasörüne yazılır | Firefox'un belgelenmiş yolu. Zen 1.25b (macOS) bu klasörü okuyor; geçici yüklenen eklentiyle indirme yakalama elle doğrulandı (2026-12-05). |
| Sidecar yalnızca `tauri.bundle.conf.json` ile | `externalBin` normal `cargo build/test`'te dosyanın varlığını şart koşar; CI'yi bozmasın. |
| npm Tauri paketleri crate sürümüne sabit (`api ~2.12`, `plugin-dialog ~2.8`) | Tauri CLI uyumsuz minor sürümlerde derlemeyi reddeder. |
| Medya: seçim sıradan motor indirmelerine dönüşür, birleştirme sonradan (`MediaService`, `media_jobs`) | Akışlar da paralel bağlantı, duraklat/sürdür ve hız sınırından yararlanır; birleştirme yeniden başlatmaya dayanır. |
| HLS/DASH sahte şemalarla (`hls+https`, `dash+https`) `SegmentedFetcher`'a gider | Segmentler tek sanal dosya; boyutlar paralel probe ile (16 eşzamanlı) öğrenilince Range'ler parçalara eşlenir. Boyut bilinmezse sıralı indirilir. |
| `yt-dlp` yalnızca çözer, indirmez; `ffmpeg -c copy` birleştirir; ikisi de sistemden (`ToolFinder`) | Hızır'ın çok bağlantılı motoru kullanılır, paket küçük kalır, araçlar ayrı güncellenir. googlevideo Range'i destekliyor (206 doğrulandı). |
| Instagram videoları sayfa adresinden (`/p/`, `/reel/`, hikâye) yt-dlp ile çözülür; ağdan görülen parçalar sunulmaz | Instagram ses ve görüntüyü ayrı, `bytestart`/`byteend` parçalarıyla oynatır; tek dosya yoktur, liste video oynadıkça büyüyordu. |
| Tarayıcı çerezleri yt-dlp'ye geçici Netscape dosyasıyla (0600, `--cookies`) verilir | Instagram ve yaş sınırlı videolar oturum ister; komut satırındaki çerez diğer süreçlerce okunabilirdi. |
| YouTube ses seçimi: stereo AAC/Opus, `-drc` ve 5.1/AC-3 en sona | Gerçek format listesinde "en yüksek bit hızı" 5.1 veya E-AC-3 seçiyordu. |
| Medya parçaları `DownloadGroup` ile tek satır; birleşince grup temizlenir | Kullanıcı `.partN` dosyalarını görmez; satır toplam boyut/hız gösterir, hepsi bitince "Birleştiriliyor". Gruplama arayüzde (`items`), motor parçaları ayrı indirir. |
| Medya parçalarının "tamamlandı" bildirimi gösterilmez (`*.partN.ext`) | Kullanıcı yalnızca birleşmiş dosya için bildirim alır; parça hatası yine bildirilir. |
| Bilgi ve ilerleme pencereleri (IDM tarzı) aynı frontend'in küçük pencereleri; sayfa `initialization_script` ile `__HIZIR_ROUTE__` | URL'ye hash koymak `WebviewUrl::App`'te güvenilir değil; tek paket, ayrı giriş noktası yok. Pencereler kapatılınca yok edilir. |
| `TauriSink::is_active` herhangi bir pencere açıkken | İlerleme penceresi ana pencere kapalıyken de canlı veri almalı. |
| İlerleme penceresi: Windows 11 tarzı hız grafiği (x = ilerleme, y = hız) + sıkıştırılmış mod; seçim `localStorage`'da, pencere `resize_window` ile boyutlanır | Kopyalama penceresindeki gibi hızın değişimi bir bakışta görülür; küçük modda yalnızca ad, yüzde, hız ve çubuk. Grafik pencere açıldığı andan itibaren çizilir (geçmiş saklanmaz). |
| Koyu tema nötr gri (VS Code: `#1e1e1e`, `#252526`, `#3c3c3c`, metin `#cccccc`) | Kullanıcı mavi tonlu koyu temayı istemedi. |
| Ana renk indigo: açıkta `#4F46E5`, koyuda `#818CF8` (simge, eklenti düğmeleri, sürükleme simgesi dahil) | Turkuaz yerine daha kurumsal, açık kaynak araçlarına uygun ton; kullanıcı üç seçenek arasından seçti (2026-12-05). Zemin griler nötr kaldı. |
| İlerleme ayrıntısı `Engine::details` ile çekilir (500 ms), olay akışına girmez | Bağlantı/segment görünümü yalnızca açık ilerleme penceresi için gerekli; tick ve IPC yükü artmaz. |
| "Bitince" eylemleri ve indirme başına hız sınırı yalnızca bellekte (`AfterDoneTable`) | IDM gibi bu çalışmaya özel; medya parçalarında (`.partN`) çalışmaz. |
| Kuyruklar `Settings.queues`, ana kuyruk id 0 (eski `max_concurrent`/`queue_window`); indirmede `queue` sütunu (migrasyon 4) | Eski ayarlar bozulmadan çok kuyruğa geçildi; zamanlayıcı her kuyruğu kendi penceresi ve slotuyla ayrı değerlendirir. |
| Ana pencerede `dragDropEnabled: false`, dışarı sürükleme `tauri-plugin-drag` ile | Tauri'nin dosya bırakma yakalaması HTML5 sürükle-bırakı (bağlantı bırakma) engelliyordu. |
| Bağlantı seçici ve site tarayıcı aynı `LinkOffer` + `links-N` penceresini kullanır | Eklentiden ya da taramadan gelsin, seçim, süzme ve ekleme tek yerde. |
| Saatlik kota: kota dolunca ortak limiter 1 KB/sn (sıfır değil) | Uyuyan worker saat bitince uyanmazdı; bağlantılar da kopmaz. Saat ilk bayt ile başlar. |
| Site girişi `Settings::headers_for` ile istek anında eklenir, indirmenin kendi `Authorization`'ı önceliklidir | Kayıtlara parola yazılmaz, giriş değişince eski indirmeler yeni bilgiyle sürer. |
| Site tarayıcı HTML'i kendi küçük ayrıştırıcısıyla okur (`href`/`src`, `<base>`) | Ek bağımlılık yok; JavaScript ile üretilen bağlantılar görülmez (eklentideki "Tümünü indir" görür). |
| Linux'ta `productName` "Hizir", Windows'ta yalnızca NSIS (`tauri.{linux,windows}.conf.json`) | deb/rpm paket adı "ı" kabul etmiyor; WiX/MSI 1252 kod sayfasıyla "ı"yı yazamıyor. |
| Açılışta başlatma `tauri-plugin-autostart` (macOS LaunchAgent, `--hidden`); durum ayarlarda değil işletim sisteminde | Kullanıcı sistem ayarlarından kapatırsa arayüz yine doğru gösterir. |
| Tarayıcıda geliştirme için `src/dev/mock.ts` | Yalnızca DEV veya `VITE_MOCK_IPC` ile ve Tauri dışında yüklenir, üretim paketine girmez. |
| Otomatik güncelleme `tauri-plugin-updater` ile, yalnızca Rust'tan (`update.rs`); GitHub `releases/latest/download/latest.json`, `requireSignedVersion` | Ek sunucu yok, JS izni gerekmez. Kurulum, hiçbir indirme sürmüyorken ve pencere kapalıyken ya da kullanıcı isteyince; önce motor kapatılır, sonra yeniden başlatılır. |
| `createUpdaterArtifacts` yalnızca `tauri.bundle.conf.json`'da | İmza anahtarı (`TAURI_SIGNING_PRIVATE_KEY`) olmadan derleme düşer; normal derleme ve CI etkilenmesin. |

## Bilinen eksikler

- Pano otomatik izlenmiyor (yalnızca yapıştır / Cmd+V).
- Windows verimlilik modu, yavaş ayna eleme yok.
- Uygulama yeniden başlayınca hash doğrulaması baştan okunur.
- Host başı bağlantı limiti ve proxy değişikliği yeniden başlatma ister.
- Firefox/Zen'de eklenti şimdilik geçici yükleniyor; kalıcı kurulum için AMO imzası gerekir. POST ile başlayan indirmeler uygulamada tekrarlanamaz.
- Eklentinin indirme yakalaması için otomatik tarayıcı testi yok (Zen'de elle doğrulandı).
- `ipc.json` uygulama sinyalle öldürülünce kalır (zararsız: host bağlanamazsa uygulamayı yeniden başlatır).
- Medya: DASH'te yalnızca ilk Period okunur; çok dilli seslerde varsayılan/ilk ses seçilir; altyazı yok.
- Instagram çözümü (sayfa adresi + çerezler → yt-dlp) yalnızca birim testleriyle doğrulandı; gerçek Instagram'da elle denenmedi.
- Sayfa içi medya düğmesi için otomatik tarayıcı testi yok; gerçek YouTube zinciri yalnızca
  `#[ignore]` testle (`cargo test -p hizir-testkit --test media youtube -- --ignored`) doğrulandı.
- Birleştirme başarısız olursa parçalar klasörde kalır; elle yeniden deneme düğmesi yok.
- Bilgi/ilerleme pencereleri gerçek uygulamada elle denenmedi (tarayıcı önizlemesinde mock ile doğrulandı); her açık pencere ayrı bir WebKit içerik süreci demek.
- Bağlantı çubuğu, bağlantı tablosu, kuyruklar, kategoriler, sürükle-bırak (içeri ve dışarı), tümünü indir, kota, site girişi, virüs taraması ve site tarayıcı yalnızca tarayıcı önizlemesinde (mock) ve birim/entegrasyon testleriyle doğrulandı; gerçek uygulamada ve eklentide elle denenmedi.
- Site girişi parolaları ayarlarla birlikte SQLite'ta düz metin duruyor (işletim sistemi anahtar zinciri kullanılmıyor).
- Kota dolunca indirmeler tamamen durmaz, 1 KB/sn ile sürer; saat penceresi uygulama yeniden başlayınca sıfırlanır.
- Site tarayıcı sıralı çalışır (sayfa başına 20 sn, toplam 3 dk sınır), ilerleme göstermez ve iptal edilemez; `robots.txt`'e bakmaz.
- Virüs tarayıcı için zaman aşımı yok; sonuç yalnızca çıkış koduna göre yorumlanır.
- macOS DMG adımı Finder otomasyon izni ister; `bun run bundle:app` yalnızca `.app` üretir.
- Güncelleme: Linux'ta yalnızca AppImage kendini günceller (deb/rpm desteklenmez, ayarlarda bildirilir); geliştirme derlemesinde kapalı. Windows'ta tarayıcının açık tuttuğu `hizir-native-host` NSIS kurulumunu kilitleyebilir; macOS Apple Silicon'da 0.1.2 → 0.1.3 "Kur ve yeniden başlat" ile elle doğrulandı (2026-12-05); Windows, Linux ve kendiliğinden (boşta) kurulum denenmedi. macOS'ta imzasız uygulama güncellenince sistem izinleri yeniden sorulabilir.
