# Hızır: Uygulama planı (onay bekliyor)

Kaynak: `hizir-prompt.md`. Bu doküman mimariyi, ana trait'leri, teknoloji kararlarını ve kilometre taşlarını özetler. Onaydan sonra kilometre taşı 1 ile başlanır.

Ortam: Rust 1.100, Bun 1.4.4, Node 26, Xcode mevcut. Paket yöneticisi **bun** (kullanıcı kararı): `bun install`, `bun run`, `bunx`. Tauri CLI `@tauri-apps/cli` dev bağımlılığı olarak eklenir, `bun tauri dev` ile çalışır. Testler vitest ile (`bun run test`).

---

## 1. Mimari

```
            ┌──────────────── app/src-tauri (composition root) ────────────────┐
            │  Tauri commands/events, tray, pencere yaşam döngüsü, DI kurulumu  │
            └───────┬───────────────────────────────┬──────────────────────────┘
                    │ bağımlı                       │ bağımlı
        ┌───────────▼───────────┐       ┌───────────▼────────────┐
        │  hizir-infra          │──────▶│  hizir-core            │
        │  HttpFetcher (reqwest)│ impl  │  domain/  (saf, I/O yok)│
        │  SqliteStore          │ eder  │  ports/   (trait'ler)   │
        │  PositionalFile       │       │  app/     (use-case'ler)│
        │  TokenBucket          │       └────────────────────────┘
        └───────────────────────┘
  native-host ──▶ core (IPC tipleri)        cli ──▶ core + infra (headless test)
```

Bağımlılık yönü daima içe doğru. `hizir-core` yalnızca `tokio` (`sync`, `time`, `macros`, `rt`), `tokio-util` (`CancellationToken`), `bytes`, `futures-core`, `async-trait`, `thiserror` kullanır. Bunlar I/O kütüphanesi değil; `bytes` ağdan gelen tamponun kopyasız taşınması için şart.

### Crate'ler
| Crate | Sorumluluk |
|---|---|
| `hizir-core` | Domain modelleri, port trait'leri, motor (Engine), SegmentPlanner, dinamik bölme, Scheduler/Queue, tick, ETA/EMA |
| `hizir-infra` | `HttpFetcher`, `SqliteStore`, `PositionalFile` (prealloc + pwrite), `TokenBucket`, `SystemClock` |
| `hizir-native-host` | Native Messaging stdio binary'si; eklentiden gelen URL'leri yerel IPC ile uygulamaya iletir |
| `hizir-cli` | İnce headless istemci: `hizir-cli get <url> -c 8`. Benchmark ve hata ayıklama için |
| `tests/` (workspace üyesi `hizir-testkit`) | Range destekli `axum` test sunucusu (hata enjeksiyonu: kopma, 429, ETag değişimi, Range'siz mod) + entegrasyon testleri |

---

## 2. Domain modeli (özet)

```rust
pub struct DownloadId(pub u64);
pub struct ByteRange { pub start: u64, pub end: u64 }        // [start, end) yarı açık

pub enum DownloadState { Queued, Probing, Running, Paused, Completed, Failed(FailureReason), Cancelled }
// Geçişler tek bir fonksiyonda: DownloadState::transition(self, DownloadEvent) -> Result<Self, InvalidTransition>

pub struct Segment { pub id: u32, pub range: ByteRange, pub downloaded: u64 }  // kalıcı görünüm
pub struct RemoteMeta { pub size: Option<u64>, pub accepts_ranges: bool,
                        pub etag: Option<String>, pub last_modified: Option<String>,
                        pub file_name: Option<String> }
pub struct Download { pub id, pub sources: Vec<Url>, pub target: PathBuf, pub meta: Option<RemoteMeta>,
                      pub state: DownloadState, pub segments: Vec<Segment>, pub limits: Limits, ... }
```

---

## 3. Port'lar (trait imzaları)

Dinamik dağıtım (`Arc<dyn Trait>`) gerekiyor çünkü fetcher URL şemasına göre çalışma anında seçilecek (OCP: FTP eklemek = yeni impl + kayıt). Kutulama istek başına bir kez olur, chunk başına değil.

```rust
/// Bir kaynaktan bayt çeker. Sözleşme: `fetch` dönen akış tam olarak `range` kadar bayt üretir
/// ya da hata verir; fazlası/eksiği `FetchError::ShortRead` sayılır.
#[async_trait]
pub trait Fetcher: Send + Sync {
    fn supports(&self, url: &Url) -> bool;
    async fn probe(&self, req: &SourceRequest) -> Result<RemoteMeta, FetchError>;
    async fn fetch(&self, req: &SourceRequest, range: Option<ByteRange>,
                   validator: Option<&Validator>) -> Result<ByteStream, FetchError>;
}
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, FetchError>> + Send>>;

/// Hedef dosya. Sözleşme: `write_at` konumsal ve iş parçacığı güvenli; `sync` sonrası yazılanlar kalıcı.
/// Engelleyici: çağıran bunu async thread'de değil yazıcı thread'inde çağırır.
pub trait FileSink: Send + Sync {
    fn write_at(&self, offset: u64, buf: &[u8]) -> Result<(), StorageError>;
    fn sync(&self) -> Result<(), StorageError>;
}
pub trait Storage: Send + Sync {
    fn create(&self, path: &Path, size: Option<u64>) -> Result<Arc<dyn FileSink>, StorageError>; // prealloc dahil
    fn open_existing(&self, path: &Path) -> Result<Arc<dyn FileSink>, StorageError>;
    fn available_space(&self, dir: &Path) -> Result<u64, StorageError>;
}

/// Kalıcılık. Sözleşme: `checkpoint` atomiktir (tek transaction).
#[async_trait]
pub trait StateStore: Send + Sync {
    async fn insert(&self, d: &NewDownload) -> Result<DownloadId, StoreError>;
    async fn checkpoint(&self, batch: &[Checkpoint]) -> Result<(), StoreError>;
    async fn load_unfinished(&self) -> Result<Vec<Download>, StoreError>;
    async fn page_finished(&self, cursor: Option<DownloadId>, limit: u32) -> Result<Vec<DownloadSummary>, StoreError>;
    async fn settings(&self) -> Result<Settings, StoreError>;
    async fn save_settings(&self, s: &Settings) -> Result<(), StoreError>;
}

/// Hız sınırı. Sözleşme: `acquire(n)` n bayt için izin verene kadar bekler; sınırsızsa hemen döner.
#[async_trait]
pub trait RateLimiter: Send + Sync {
    async fn acquire(&self, bytes: u32);
    fn set_rate(&self, bytes_per_sec: Option<u64>);
}

/// Arayüze/dışa olay. Sözleşme: engellemez; dinleyici yoksa `is_active() == false` ve motor diff üretmez.
pub trait EventSink: Send + Sync {
    fn is_active(&self) -> bool;
    fn progress(&self, patches: &[ProgressPatch]);
    fn lifecycle(&self, event: LifecycleEvent);   // eklendi, bitti, hata, kaynak değişti
}

pub trait Clock: Send + Sync { fn now(&self) -> Instant; }   // testte sahte saat
```

Testlerde her port için mock var; bu, trait'lerin varlık gerekçesi (İlke 1).

---

## 4. Motor tasarımı (core/app)

- **Engine**: indirme başına bir `DownloadTask`. Akış: `probe → doğrulama (boş alan, kaynak değişimi) → Storage::create (prealloc) → worker'lar`.
- **SegmentTable**: indirme başına küçük bir `Mutex<Vec<SegmentSlot>>`. Kilit yalnızca parça sınırında (iş alma, bölme) alınır; chunk başına ilerleme `AtomicU64` ile. Sıcak yolda kilit yok.
- **SegmentPlanner** (saf fonksiyonlar): ilk plan + `steal()`: boşta kalan worker, kalan işi en büyük slotu ortadan böler, ikinci yarıyı alır. `MIN_SPLIT = 1 MiB` (ayar). Bölme, sahibin o an yazdığı noktanın ötesinden yapılır; sahip, atomik `end` değerini okuyarak sınırda durur.
- **Yazma yolu**: worker → kendi ~512 KiB tamponu → bounded `mpsc` → indirme başına tek yazıcı (`spawn_blocking` içinde döngü) → `write_at`. Kanal dolarsa worker bekler (backpressure). Tampon boyutu M3'te 256 KiB / 512 KiB / 1 MiB ile ölçülüp sabitlenir.
- **Tek tick** (`Ticker`, varsayılan 250 ms): EMA hız, ETA, diff üretimi (sadece değişen alanlar), uyarlanabilir bağlantı kontrolü, her 6 tick'te checkpoint (fsync + tek SQLite transaction), zamanlayıcı kontrolü. Aktif indirme yoksa tick task'ı durur (`Notify` ile uyanır).
- **Uyarlanabilir bağlantı**: 4 ile başla; her ~2 sn'de toplam EMA hız önceki pencereden ≥ %10 fazlaysa +2 worker (üst sınıra kadar); artış yoksa dur. 429/503/bağlantı reddi → yarıya indir, o host için tavanı düşür.
- **HostLimiter**: host başına `Semaphore`; tüm indirmeler aynı host için toplam bağlantıyı paylaşır, adil olsun diye indirme başına taban 1 bağlantı.
- **Hız sınırı**: global + indirme başına iki `TokenBucket`; worker her tampon için ikisinden de `acquire` eder. Bucket atomik CAS ile; bekleme `tokio::time::sleep`.
- **İptal**: indirme başına `CancellationToken`, worker'lar `child_token`. Pause = iptal + checkpoint; resume = kalıcı segmentlerden yeniden plan.
- **Kaynak değişimi**: devam ederken `If-Range`/ETag doğrulaması; uyuşmazlık → `LifecycleEvent::SourceChanged`, kullanıcı "baştan başla" ya da "iptal" seçer.
- **Yeniden deneme (Faz 2)**: worker düzeyinde üstel bekleme + jitter; kalıcı hata sayısı eşiği aşınca indirme `Failed`.

---

## 5. Teknoloji kararları (öneriler; dokümandan sapmalar **kalın**)

| Konu | Karar | Gerekçe |
|---|---|---|
| SQLite | `rusqlite` (bundled) | Senkron, küçük, derleme anı makrosu/DB gerekmez; yazmalar zaten toplu ve seyrek. Tek bir DB thread'i + kanal ile async'e köprü. `sqlx` burada gereksiz ağırlık |
| Async trait | **`async-trait`** | `dyn` uyumlu async trait gerekiyor (çalışma anında fetcher seçimi). Maliyet istek başına bir `Box` |
| DNS önbelleği | **reqwest `hickory-dns` özelliği** | Hickory TTL'e uyan önbelleği zaten yapıyor; tek `Client` paylaşıldığı için tüm parçalar ve aynı host'a giden indirmeler sonucu paylaşır. Kendi resolver'ımızı yazmıyoruz |
| Prealloc + boş alan | **`fs4`** | `fallocate` / `F_PREALLOCATE` / Windows `SetFileInformationByHandle` güvenli API'yle; `unsafe` gerekmez. Desteklenmezse `set_len` (sparse) |
| `SetFileValidData` | **Kullanılmayacak** | Yönetici yetkisi ister ve diskteki eski verinin dosyada görünmesine yol açar (güvenlik açığı). `SetEndOfFile` yeterli |
| Konumsal yazma | `std` `FileExt::write_at` / `seek_write` | ~15 satırlık `cfg` köprüsü, bağımlılık yok |
| Rust↔TS tipleri | **`tauri-specta` + `specta`** | Command ve event'leri birlikte tipli üretir; `ts-rs` sadece tipleri üretir. Kararlı sürüm yoksa `ts-rs`'e düşeriz |
| Sanal liste | Kendi yazımımız (~60 satır, sabit satır yüksekliği) | Bağımlılık eklemeye değmez |
| Checksum + dinamik bölme | **Sıralı hash task'ı** | SHA-256/MD5 parça hash'leri birleştirilemez. Hash task'ı "kesintisiz önek" (contiguous prefix) ilerledikçe o bölgeyi okuyup hash'ler; veri sayfa önbelleğinde olduğu için ucuz ve indirmeyle eşzamanlı. Bitişte yalnızca son kuyruk kalır. Dosyanın tamamı sonradan bir daha okunmaz ama sayfa önbelleğinden okuma vardır, bunu açıkça belirtiyorum |
| Paket yöneticisi | bun | Kullanıcı kararı; CI'da `oven-sh/setup-bun` |
| Global allocator | `mimalloc`, M3 benchmark'ında karşılaştırılır | Kazanç yoksa kaldırılır |

---

## 6. Arka plan modu ve bellek

- Son pencere kapanınca `WebviewWindow::destroy()`; `RunEvent::ExitRequested` içinde `prevent_exit()` ile süreç tepside yaşar. Tepsi/bildirim tıklanınca pencere yeniden oluşturulur, ilk durum `snapshot` command'iyle store'dan gelir.
- Pencere yokken `EventSink::is_active() == false` → diff üretilmez.
- macOS App Nap: aktif indirme varken `NSProcessInfo beginActivity` (`objc2-foundation`), boşta bırakılır. Windows: boşta `PROCESS_POWER_THROTTLING` (efficiency mode).
- Ölçüm: macOS'ta `footprint`/Activity Monitor ile ana süreç + `WebContent` + `Networking`; Windows'ta ana süreç + tüm `msedgewebview2.exe`. Yöntem README'ye, sonuçlar her kilometre taşı özetine.
- **Risk notu:** Arka planda ≤ 20 MB ulaşılabilir görünüyor (Tauri ana süreci + tokio + reqwest/rustls). Pencere açık ≤ 80 MB macOS'ta sınırda olabilir; WKWebView süreçleri tek başına 40–60 MB tutuyor. M6'da ölçüp raporlayacağım.

---

## 7. Arayüz

Dokümandaki Atomic Design yapısı aynen (`tokens/atoms/molecules/organisms/templates/pages/stores/api`). Svelte 5 runes, TS strict, ESLint + Prettier, vitest. Diff yamaları `api/` katmanında toplanır, `requestAnimationFrame` ile bir karede store'a uygulanır; ilerleme çubukları `transform: scaleX()`. Tema `prefers-color-scheme` ile, CSS değişkenleri. UI kütüphanesi yok (shadcn bu projede kullanılmayacak; doküman "ağır UI kütüphanesi yok" diyor).

---

## 8. Kilometre taşları

| # | İçerik | Bitti sayılması |
|---|---|---|
| 1 | Workspace iskeleti, `git init`, release profili, `rustfmt`/`clippy` (pedantic) ayarları, GitHub Actions matrisi (mac/win/linux: build + test + clippy), proje `CLAUDE.md` (karar günlüğü) | `cargo clippy -- -D warnings` temiz, CI dosyası hazır |
| 2 | `core`: domain, durum makinesi, port'lar, `SegmentPlanner` + `steal()`, EMA/ETA | Birim testleri (bölme sınırları, min parça, durum geçişleri) |
| 3 | `infra`: `HttpFetcher`, `PositionalFile`, `TokenBucket`; tek/çok parçalı indirme; test sunucusu; `hizir-cli`; tampon boyutu + mimalloc ölçümü | Hash eşitliği, Range'siz sunucu, 1 GB benchmark raporu |
| 4 | Pause/resume, `SqliteStore` + checkpoint, dinamik bölme motorda, hız sınırı, ETag değişimi, uyarlanabilir bağlantı, HostLimiter | Duraklat → süreci öldür → devam → hash aynı; hız sınırı toleransı; adaptif vs sabit 8 benchmark |
| 5 | Kuyruk, eşzamanlı N indirme, zamanlayıcı mantığı (başlat/durdur saatleri), tek tick | Scheduler birim testleri (sahte saat) |
| 6 | Tauri kabuğu, tepsi, bildirim, pencere destroy/yeniden oluşturma, App Nap, Atomic Design MVP ekranları, tipli API | Uygulama açılıyor, indirme ekle/duraklat/devam; bellek ölçümü |
| 7 | Faz 2: MV3 eklenti + native host, kategoriler, zamanlayıcı (bitince kapat), backoff, checksum, proxy/Basic auth/cookie | Eklentiden yakalanan indirme uygulamada başlıyor |

Faz 3 için sadece genişleme noktası: `Fetcher` kaydı şemaya göre (`FetcherRegistry`), `yt-dlp` sidecar ileride ayrı bir `Fetcher` olur.

---

## 9. Onayını istediğim kararlar

1. **Konum:** `/Users/emrah/sources/repos/hizir` (bu planın bulunduğu yer). `git init` yapılsın mı, bir GitHub uzak deposu var mı? CI'ın gerçekten koşması için gerekir.
2. **Teknoloji sapmaları** (Bölüm 5'teki kalın satırlar): `async-trait`, reqwest `hickory-dns`, `fs4`, `tauri-specta`, `SetFileValidData` kullanılmaması.
3. **Checksum yaklaşımı:** sıralı hash task'ı (sayfa önbelleğinden okuma) kabul mü?
4. **Veritabanı şeması** (geri dönüşü zor): `downloads`, `segments`, `settings` (anahtar-değer) tabloları + `PRAGMA user_version` ile basit migration. Taslak M4 başında ayrıca gösterilecek.
5. **Kilometre taşı akışı:** her kilometre taşından sonra durup özet sunayım mı, yoksa 1–5'i arka arkaya bitirip M6 öncesi mi durayım?
