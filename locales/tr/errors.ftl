# Hata iletileri. Anahtar = hata kodunun noktaları tire yapılmış hâli (docs/specs/error-codes.md).

auth-unauthenticated = Giriş yapmadınız.
auth-forbidden = Bunu yapmaya izniniz yok ({ $action }).
auth-device_revoked = Bu cihaz ({ $device_id }) kaldırıldı ve artık bağlanamaz.
protocol-unsupported_generation = Bu sürüm uyumlu değil: sunulan { $offered }, desteklenen { $supported }.
protocol-capability_missing = Karşı taraf { $capability } özelliğini desteklemiyor.
protocol-invalid_message = İstek geçerli değildi (alan: { $field }).
protocol-producer_mismatch = { $node_id } makinesi başka bir adla ({ $producer_id }) kaydedilmiş olaylar gönderdi; hub bunları kabul etmedi.
node-offline = { $node_id } makinesi bağlı değil.
node-unknown = { $node_id } makinesi bu hub tarafından tanınmıyor.
node-timeout = { $node_id } makinesi zamanında yanıt vermedi.
node-policy_denied = { $rule ->
        [registry_signed_start] { $kind } başlarken programını indirir; bu yüzden onu yalnızca güvendiğiniz cihazlardan birinde imzalanan bir başlatma başlatabilir (penceredeki Başlat ya da terminal istemcisinde klasörde başlatma), hub tek başına başlatamaz.
        [registry_off] Bu makinenin politikası ACP kayıt defterinin ajanlarını kapatıyor (`agents.registry`: `off`); { $kind } başlatılmadı.
        [registry_denied] Bu makinenin politikası { $kind } ajanını kapatıyor (`agents.registry.deny`).
        [policy_unreadable] Bu makinenin politika dosyası okunamıyor, bu yüzden { $kind } başlatılmadı: içindeki bir satır onu kısıtlıyor olabilir. agora doctor dosyanın adını söyler.
       *[other] { $node_id } makinesi buna izin vermiyor (kural: { $rule }).
    }
node-resource_limit = { $resource } için makine sınırına ulaşıldı (sınır: { $limit }).
workspace-unknown = Bu makine { $path } klasörünü bir ajan için oluşturmadı, orada hiçbir şey temizlemez.
project-not_found = { $project_id } projesi bulunamadı.
worktree-dirty = { $path } içinde kaydedilmemiş değişiklikler var.
worktree-exists = { $branch } dalı için bir çalışma alanı zaten var.
worktree-unmerged = { $branch } dalındaki değişiklikler başka hiçbir yerde kayıtlı değil.
agent-not_found = { $agent_id } ajanı bulunamadı.
agent-kind_unknown = { $kind } ajan türü kullanılamıyor.
agent-install-index_invalid = Bu makinenin kurulabilir ajan listesi okunamıyor ya da güvendiği bir anahtarla imzalı değil, bu yüzden { $name } kurulmadı ({ $detail }).
agent-install-not_approved = { $name } kurulumu güvenilen bir cihaz tarafından onaylanmadı, bu yüzden hiçbir şey kurulmadı ({ $detail }).
agent-install-approval_mismatch = { $name } kurulumunun yapacağı şey onayladıktan sonra değişti. Tekrar bakın ve yeni planı onaylayın ({ $detail }).
agent-install-download_failed = { $name } indirilemedi ({ $detail }).
agent-install-checksum_mismatch = { $name } indirmesi listenin belirttiği dosya değil, bu yüzden kurulmadı ({ $detail }).
agent-install-signature_invalid = { $name } indirmesi yayıncısı tarafından imzalanmamış, bu yüzden kurulmadı ({ $detail }).
agent-install-needs_admin = { $name } kurulumu burada bir yönetici gerektiriyor ({ $detail }).
agent-install-disk_full = { $name } kurmak için yeterli boş disk alanı yok ({ $detail }).
agent-install-verify_failed = { $name } indirildi ama beklendiği gibi başlamadı, bu yüzden kullanılan sürüm kalıyor ({ $detail }).
agent-install-timeout = { $name } kurulumu çok uzun sürdü ve durduruldu ({ $detail }).
agent-install-unsupported_platform = { $name } için bu makinenin sistemine uygun bir indirme yok ({ $detail }).
agent-install-unsupported_format = { $name } indirmesi bu makinenin açamadığı bir biçimde ({ $detail }).
agent-install-not_offered = { $name } bu makinenin kurulabilir ajan listesinde yok ({ $detail }).
agent-install-in_progress = { $name } bu makinede zaten kuruluyor ({ $detail }).
agent-install-revoked = { $name } adlı ajanın bu sürümü yayıncısı tarafından geri çekildi, bu yüzden kurulmadı ({ $detail }).
agent-install-downgrade = { $name } adlı ajanın bu sürümüne geri dönmeye burada izin verilmiyor ({ $detail }).
agent-publisher_revoked = { $kind } bağdaştırıcısı, kayıt defterinin iptal ettiği { $publisher } yayımcısından geliyor. Kaldırın ya da başka bir yayımcıdan kurun.
agent-sandbox_unavailable = Bu makine ajanları kısıtlayacak şekilde ayarlı ({ $level }), ancak { $kind } burada kısıtlanamıyor; bu yüzden başlatılmadı.{ $reason ->
        [broad_write_grant] {" "}Kullanacağı bir klasöre her kullanıcı yazabiliyor.
        [control_token_reachable] {" "}Verilecek bir klasör, bu makinedeki Agora'nın sizi ajanlardan ayırmak için kullandığı anahtarı içeriyor; ajan sizin yerinize işlem yapabilirdi. Bu makinenin Agora klasörünü ajanların kullanabildiği klasörlerin dışında tutun; agora doctor hangisi olduğunu söyler.
        [label_failed] {" "}Kullanacağı bir klasör kısıtlı ajanlar için işaretlenemiyor: orada etiketini değiştiremezsiniz (D: gibi bir veri sürücüsünün varsayılan izinleri bunu vermez). O klasör için bir kez `agora confinement prepare-folder` çalıştırın; klasörün içinde çalıştırılan `agora doctor` bunu söyler.
        [protected_path_unresolved] {" "}Bu makinenin kendi Agora klasörü bulunamıyor; ajana kapalı tutulamazdı.
        [protected_path_reachable] {" "}Verilecek bir klasör bu makinenin kendi Agora dosyalarını (verilerini ya da ajan türlerini) içeriyor ya da onlara götürüyor ve bu sistem onları ajanın kullanabildiği bir klasörün içinde kapalı tutamıyor. Onları oradan taşıyın (/tmp, /var ya da /opt altına koymayın); neden bir ayarsa agora doctor hangisi olduğunu söyler. Hiçbirini söylemiyorsa, ajana verilen bir klasör başlarken onlara giden bir bağlantıydı: o bağlantıyı denetleyip kaldırın.
        [secrets_reachable] {" "}Verilecek bir klasör bu makinenin sakladığı gizli bilgileri içeriyor. O klasörü bu makinenin ajan kurallarından çıkarın.
        [writable_is_link] {" "}Kullanabileceği bir dosya ya da klasöre, yazabileceği bir yerdeki bağlantı üzerinden ulaşılıyor; o bağlantıyı kendisi yapmış olabilir. Bağlantıyı kontrol edin: siz yapmadıysanız silin. Agora böyle bağlantıları, sizin yaptıklarınızı da (bir dotfiles bağlantısı) izlemez.
        [writable_has_links] {" "}Yazabileceği bir dosyanın başka bir yerde de bir adı var (sabit bağlantı); ona yazmak orayı da değiştirirdi. O bağlantıyı silin (ya da yerine bir kopya koyun) ve yeniden başlatın. node_modules, target ve .git içindeki bağlantılar denetlenmez.
        [worktree_not_folder] {" "}Klasörü artık düz bir klasör değil (yerine bağlantı gibi bir şey konmuş).
        [window_station_refused] {" "}Bu makinenin masaüstü oturumu ona açılamadı; programlarının başlaması için bu gerekir.
       *[other] {""}
    }
agent-not_authenticated = { $kind }, { $node_id } makinesinde giriş yapmamış.
agent-sign_in_required = Bu ajanın başlayabilmesi için bu makinede oturum açılması gerekiyor ({ $methods }). { $how ->
        [terminal] Oturum açmak için bu makinede bir terminalde { $command } komutunu çalıştırın, sonra ajanı yeniden başlatın.
       *[other] Bu makinede ajanın kendi girişiyle, belgelerinin söylediği gibi oturum açın, sonra ajanı yeniden başlatın.
    }
# F2460 (mac/agent-40): needs a native read.
agent-sign_in_confined = Bu ajanın başlayabilmesi için bu makinede oturum açılması gerekiyor ({ $methods }). Ajan bir tarayıcıyla oturum açıyor, ama bu makinede klasörüyle sınırlıyken tarayıcı açamıyor. Bu makinede bir terminalde ajanın kendi girişiyle, belgelerinin söylediği gibi oturum açın, sonra ajanı yeniden başlatın.
# ADR-0154: needs a native read.
agent-session_not_found = { $kind } ajanının o önceki konuşması artık makinede bu klasörde değil. Hiçbir şey başlatılmadı; yeniden seçin.
agent-session_in_use = Bu makinedeki bir ajan ({ $agent_id }) o konuşmayı zaten tutuyor. Hiçbir şey başlatılmadı; bunun yerine o ajana gidin.
agent-sign_in-not_pending = Bu makinede artık { $agent_id } olarak oturum açılmayı bekleyen bir şey yok: ajanı yeniden başlatın.
agent-sign_in-method_unknown = { $agent_id } ajanı { $method_id } oturum açma yöntemini sunmuyor.
agent-sign_in-approval_mismatch = { $agent_id } için seçilen { $method_id } oturum açma yöntemi bu makinenin sunduğu yöntem değil, bu yüzden hiçbir şey çalıştırılmadı. Yeniden seçin.
agent-sign_in-busy = { $agent_id } için bu makinede zaten bir oturum açma sürüyor.
agent-account_unavailable = { $kind }, bu makinede onun için seçilen hesapla başlatılmadı{ $reason ->
        [no_isolation] : bu tür bir hesabın ayarlarını ayrı tutamıyor, bu yüzden onun için hesap seçilemez.
        [missing] : o hesap bu makinede yok ya da klasörü yok. Başka bir hesap seçin ya da agora node account use ile hiçbirini.
        [confined] : ajanlar burada kısıtlı çalışıyor ve bu makine o hesabın klasörünü kısıtlı bir ajana henüz veremiyor (bir çalışma onu hâlâ eski yerinde kullanıyor ya da sistem veya bu düğümün düzeni buna izin vermiyor).
        [confinement] : o hesabı daha önce kısıtlı bir ajan kullandı, bu yüzden sahip agora node account trust çalıştırana kadar daha gevşek kısıtlanmış bir ajan onu kullanamaz.
        [unreadable] : bu makinedeki hesap listesi okunamıyor.
        [invalid] : bu, bu makinenin bir hesabı değil.
        [removed] : bu ajanın başlatıldığı hesap bu makineden kaldırıldı, bu yüzden başka bir hesapla sürdürülmedi. Onu yeniden başlatın ve hesabını seçin.
       *[other] .
    } Onun yerine başka hiçbir şey kullanılmadı.
agent-blocked = { $reason ->
        [not_ready] { $agent_id } ajanı hâlâ başlıyor ve giriş kutusu henüz görünmüyor, bu yüzden mesaj gönderilmedi. Biraz sonra yeniden deneyin.
        [typed] Mesaj { $agent_id } ajanına yazıldı ama giriş kutusunda doğrulanamadı, bu yüzden gönderilmedi. Hâlâ orada: oradan tamamlayın.
       *[other] { $agent_id } ajanı girdi bekliyor, bu yüzden mesaj gönderilmedi.
    }
agent-mode_unsupported = { $kind }, { $mode } modunu desteklemiyor.
agent-option_forbidden = { $kind }, { $option } seçeneğiyle başlatılmadı: { $policy ->
        [confined_only] bu makine bir ajanın sormadan çalışmasına yalnızca klasörüyle sınırlıyken izin veriyor ve burada sınırlanamazdı.
        [signature] böyle başlatmak için başlatma isteğinin cihazınızca imzalanması gerekir.
       *[other] bu makine ajanların sormadan çalışmasına izin vermiyor.
    }
agent-option_invalid = { $kind } başlatılmadı: "{ $option }" başlatma seçeneği onun sunduğu bir seçenek değil (ya da çok fazla seçenek var).
agent-setting_unknown = { $kind } başlatılmadı: bu makinede "{ $setting }" adlı bir ayarı yok.
agent-setting_invalid = { $kind } başlatılmadı: "{ $setting }" için seçilen değer kabul ettiği değerlerden biri değil.
agent-option_unconfirmed = { $kind } için { $option } seçeneği ajanın sormadan çalışmasını sağlar ve bu istek bunun için onayınızı taşımıyordu.
agent-running = { $agent_id } hâlâ çalışıyor. Önce durdurun.
node-online = { $node_id } bağlı. Yalnızca çevrimdışı bir makine unutulabilir.
agent-not_interrupted = { $agent_id } yarıda kalmadı ya da artık devam ettirilmek üzere sunulmuyor.
agent-session_missing = { $agent_id } kendi oturumuna devam edemiyor. Bunun yerine yeniden başlatın.
agent-folder_changed = { $agent_id } ajanının klasörü yok ya da artık başka bir projeye ait: { $path }
# t-935: changed with the English text; needs a native read.
agent-still_running = { $agent_id }, makinesinde Agora yeniden başlamadan önceki haliyle hâlâ çalışıyor. Önce durdurun, sonra devam ettirin.
agent-parent_not_running = { $agent_id } ajanını { $parent_agent_id } başlattı. Önce o ajanı devam ettirin.
approval-expired = { $approval_id } onayının süresi doldu.
approval-signature_invalid = { $approval_id } onayı doğrulanamadı.
approval-grant_required = Bu makine önce sizden izin istiyor: { $command }.
approval-scope_forbidden = Bu makine ajanların sormadan iş yapmasına izin vermiyor; yalnızca bu istek için izin verilebilir.
approval-scope_unavailable = Ajan bu istek için bu yanıtı sunmuyor. Hiçbir şey gönderilmedi; yeniden yanıtla.
approval-always_only_forbidden = Ajan “{ $action }” için izin istedi ve yalnızca hatırlayacağı bir yanıt sundu. Bu makine yalnızca tek seferlik yanıtlara izin veriyor, bu yüzden reddedildi.
approval-adapter_outdated = Bu ajanı Agora’nın eski bir sürümü başlattı; tek seferlik bir izni hatırlayabilir. Bu makine yalnızca tek seferlik yanıtlara izin veriyor: ajanı yeniden başlat, sonra yanıtla.
# t-944: needs a native read.
approval-signature_required = Bu makine yanıtın okuduğunuz şeyi adlandırmasını istiyor; bu cihaz ise eski yolla imzaladı. Bu uygulamayı ya da terminal istemcisini güncelleyin, sonra yeniden yanıtlayın ({ $domain }).
# t-946: needs a native read.
agent-no_reply = { $agent_id } için kopyalanacak bir yanıt yok ya da bu makine konuşmasını bulamıyor.
# t-946: needs a native read.
agent-reply_unsupported = Bu makine { $kind } ajanlarının yanıtlarını okuyamıyor, bu yüzden birini kopyalayamaz.
device-unknown = Hub'da sizin { $device_id } adlı bir cihazınız yok.
device-key_mismatch = { $device_id } cihazı başka bir anahtarla biliniyor.
device-untrusted = { $device_id } cihazına { $node_id } makinesinde güvenilmiyor.
device-signature_invalid = { $device_id } cihazı için imza doğrulanamadı.
device-endorsement_expired = { $device_id } cihazının onayının süresi dolmuş ya da çok uzun.
device-not_in_scope = { $device_id } cihazının onayı { $node_id } makinesi için değil.
device-revoked = { $device_id } cihazı onaylandıktan sonra kaldırıldı.
lease-held = { $path }, { $expires_at } zamanına kadar { $holder_agent_id } ajanı tarafından kullanılıyor.
board-unavailable = { $project_id } için ortak panoya şu anda ulaşılamıyor. Çalışmanız bu makinede devam ediyor.
board-full = { $project_id } projesinin yerel panosu dolu.
board-not_allowed = Bu hub'ı başka kişiler de kullandığı için ajanlara her makineyi ve ajanı göstermiyor. Hub'ın sahibi bunu açabilir.
board-recover_not_needed = { $project_id } projesinin panosu okunabiliyor, kurtarılacak bir şey yok.
board-recover_mismatch = { $project_id } panosunun kayıtlı kopyası indirdiğiniz kopya değil. Hiçbir şey değiştirilmedi. Önce yeniden indirin.
mesh-recipient_unknown = { $to } adında bir ajan veya kanal yok.
mesh-recipient_remote = { $to } bu makinedeki bir ajan değil; sorular yalnızca buradaki ajanlara ulaşır. Başka bir makineye ulaşmak için mesaj gönderin.
mesh-rate_limited = Çok hızlı mesaj gönderiyorsunuz. Biraz sonra yeniden deneyin.
mesh-body_too_large = Mesaj çok büyük (sınır: { $limit }). Bunun yerine bir referans gönderin.
mesh-too_many_refs = Çok fazla referans var (sınır: { $limit }).
mesh-too_many_asks = Yanıt bekleyen çok fazla soru var (sınır: { $limit }).
mesh-remote_helpers_off = Bu hub'da başka bir makinede ajan başlatmak kapalı. Hub'ın sahibi bunu açabilir.
share-refused = Bu makine o paylaşılan öğeyi ajanlarına vermiyor ({ $reason }).
share-secret_missing = Bu makinede paylaşılan MCP sunucusunun gerektirdiği { $secret } sırrı yok.
share-unknown = Hub'da { $name } adında paylaşılan bir öğe yok.
mesh-timeout = Zamanında yanıt gelmedi.
mesh-folder_not_allowed = Yardımcı yalnızca isteyen ajanın kendi klasöründe çalışabilir: { $folder } bunun dışında.
mesh-helper_limit = Ajan şu anda başka bir yardımcı başlatamaz (sınır: { $limit }). { $rule ->
        [depth] Bir yardımcı kendi yardımcılarını başlatamaz.
        [pending] Başka bir başlatma hâlâ yanıtınızı bekliyor.
        [prompt] İlk istemi çok uzun.
       *[other] Zaten izin verilen sayıda yardımcı çalıştırıyor.
    }
mesh-unavailable = Ağ yeniden bağlanıyor. Biraz sonra tekrar deneyin.
mesh-start_denied = Başlatma reddedildi ({ $approval_id }).
task-not_found = { $task_id } görevi bulunamadı.
task-not_open = { $task_id } görevi zaten alınmış veya bitmiş.
board-subtasks_unavailable = { $project_id } projesinin panosunda alt görevler kullanılamıyor.
task-subtask_limit = Alt görev sınırı { $limit }.
task-review_stale = { $task_id } görevinin bu incelemesi değişti. Güncel raporu açıp tekrar deneyin.
# ADR-0155: needs a native read.
task-reviewer_is_author = Bu ajan { $reviews } görevi üzerinde çalıştı, bu yüzden onu inceleyemez. { $task_id } görevini başka bir ajana verin.
task-blocked = { $task_id } görevi { $depends_on } görevini bekliyor.
task-not_owner = { $task_id } görevi başka bir ajana ait.
task-checkpoint_missing = { $task_id } görevinde onu yürüten ajanın bir ara kaydı yok, bu yüzden görev devredilmedi.
task-checkpoint_unreachable = { $task_id } görevi devredilmedi: diğer ajanın proje kopyasında henüz { $missing } yok.
task-leases_held = { $task_id } görevi devredilmedi: onu yürüten ajan hâlâ dosya tutuyor ({ $paths }).
task-transfer_reused = { $task_id } görevi devredilmedi: bu istek daha önce başka bir devir için kullanıldı.
# ADR-0155: needs a native read.
team-joining = { $project_id } projesinin ekibi ortak panoya taşınıyor. Biraz sonra tekrar deneyin.
team-not_leader = Bunu yalnızca { $project_id } projesinin lideri, sahibinin izniyle yapabilir.
team-grant_expired = { $project_id } projesinde liderin izninin süresi doldu. Sahip izni yenileyebilir.
team-grant_refused = { $reason ->
    [policy] Bu makine { $project_id } projesinin liderinin verdiği görevleri almıyor.
    [skip_permissions] { $project_id } projesinin lideri, sormadan çalışan bir ajana görev veremez.
    [version] Liderin { $project_id } projesindeki izni bu makinenin bildiğinden eski, bu yüzden kullanılmadı.
   *[other] Bu makine liderin { $project_id } projesindeki iznini doğrulayamadı, bu yüzden kullanılmadı.
}
lease-not_found = { $lease_id } kilidi bulunamadı.
lease-invalid_path = { $path } kilitlenemez.
files-not_found = { $path } bulunamadı.
files-too_large = { $path } çok büyük (sınır: { $limit }).
files-outside_root = { $path } proje klasörünün dışında.
files-secret = { $path } gizli bir dosya ve gösterilmez.
adapter-signature_invalid = { $package } paketi doğrulanamadı.
adapter-crashed = { $kind } beklenmedik şekilde durdu (çıkış kodu { $exit_code }).
adapter-agent_exited = { $stage ->
        [turn] Ajan çalışırken kapandı (çıkış kodu { $exit_code }). Yeniden başlatın. Son çıktısı: { $stderr_tail }
       *[other] Ajan hazır olmadan kapandı (adım { $stage }, çıkış kodu { $exit_code }). Yeniden başlatın. Son çıktısı: { $stderr_tail }
    }
adapter-agent_refused = Ajan başlamayı reddetti (adım { $stage }).
adapter-option_refused = Ajan { $id } seçeneğine geçmedi.
adapter-permission_unanswerable = Ajan “{ $action }” için izin istedi ama izin vermenin bir yolunu sunmadı, bu yüzden reddedildi.
adapter-no_answer = { $call ->
        [approval] { $kind } yanıtınızı { $waited_ms } ms içinde almadı. İstek hâlâ açık: biraz bekleyip yeniden yanıtlayın.
        [session] { $kind }, harekete geçmeden önce sorup sormadığını { $waited_ms } ms içinde bildirmedi ve bu makine yalnızca soran ajanlara izin veriyor; bu yüzden ona hiçbir şey gönderilmedi.
       *[prompt] { $kind } isteğinizi { $waited_ms } ms içinde onaylamadı. Biraz bekleyin; bir şey olmazsa yeniden gönderin.
    }
pair-closed = Bu hub şu anda yeni makine kabul etmiyor.
pair-limit = Çok fazla eşleştirme denemesi. { $seconds } saniye sonra yeniden deneyin.
pair-expired = Eşleştirme çok uzun sürdü ve iptal edildi.
pair-mismatch = Eşleştirme doğrulanamadı ve iptal edildi.
pair-denied = Sahibi isteği reddetti.
pair-unknown = Bu eşleştirme yok ya da sona erdi.
pair-state = Eşleştirme o adımda olmadığı için iptal edildi ({ $state }).
pair-insecure_transport = Bu şekilde giriş yapmak için hub'a güvenli bir bağlantı (https) gerekir.
pair-name_unverified = { $name } adresindeki hub doğrulanamadı, bu yüzden hiçbir şey kaydedilmedi.
pair-names_missing = Hub, sertifikasının yeni bir makinenin kullanacağı adresi içerdiğinden emin olamadı ({ $reason }: { $names }). Hiçbir şey açılmadı. Hub'ı, yeni bir makinenin kullanacağı her adres için `--name ADRES` ile başlatın, örneğin `--name 192.168.1.20`.
pair-discovery_unconfirmed = Ağda bulunan bir hub yalnızca bir terminalde onayladığınızda kullanılır. Hiçbir şey kaydedilmedi. `agora join` komutunu bir terminal penceresinde çalıştırın ya da hub'ın adresini verin: `agora join 192.168.1.20:7443`.
pair-ca_mismatch = Hub, onayladığınız sertifika otoritesini sunmadı (duyurduğu parmak izi, teslim ettiğininkiyle aynı değil), bu yüzden bu makine ona katılmadı. Hiçbir şey kaydedilmedi.
preview-port_refused = { $port } numaralı bağlantı noktası önizlenemez ({ $reason }). Yalnızca bu makinenin kendi adresinde, Agora'nın kendisine ait olmayan, makinenin sahibi izin vermedikçe 1024 ve üzerinde olan ve sahibinin engellemediği bir bağlantı noktasındaki program gösterilebilir.
preview-limit = Bu makine izin verilen en çok önizlemeye ulaştı ({ $limit }). Önce birini kapatın.
preview-expired = { $forward_id } önizlemesi sona erdi. Devam etmek için yeniden açın.
preview-unknown = Bu makinede { $forward_id } adlı bir önizleme yok.
preview-unavailable = Önizleme bu kurulumda çalışmıyor ({ $reason }). Hub üzerinde kendine ait bir adres gerekir.
agent-option_unknown = Ajanın bu değerle { $id } adlı bir ayarı yok.
agent-queue_full = Bu ajan için zaten { $limit } mesaj bekliyor. Ajanın bitirmesini bekleyin ya da geçerli turunu durdurun.
agent-run_changed = Ajanın çalışması değişti. Hedefi yeniden seçin.
agent-prompt_unsupported = Bu ajan gözden geçirilmiş Önizleme geri bildirimi alamıyor.
agent-input_conflict = Bu geri bildirim kimliği başka bir gönderime ait.
agent-input_unknown = Bu geri bildirimin sonucunu doğrulayan bir teslimat kaydı yok.
agent-approval_needed = Bu seçim ajanın sormadan çalışmasını sağlar, bu yüzden onayınızı bekliyor ({ $approval_id }). Henüz hiçbir şey değişmedi.
enroll-renew_refused = Bu makinenin sertifikası yenilenemedi ({ $reason }). Elindeki geçerli kalır; iptal edildiyse ya da süresi dolduysa hub'a yeniden katılın.
task-dispatch_limited = Son bir dakikada ajanlara { $limit } kez görev vermeyi denediniz. Biraz bekleyip yeniden deneyin.
# t-935: changed with the English text; needs a native read.
agent-program_missing = { $kind } başlamadı: bu makine { $program } programını PATH içinde bulamıyor. Programı oraya kurun ya da o makinedeki Agora'yı { $program } komutunun çalıştığı bir terminalden başlatın.
agent-node_restart_needed = { $kind } başlamadı: bu makinedeki Agora çalışırken güncellendi, bu yüzden kısıtlı ajanları kendi ad alanlarını alamıyor. Agora'yı yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmeti), sonra ajanı yeniden başlatın.
theme-catalog_off = Bu hub'da topluluk tema kataloğu kapalı. Sahibi agora hub themes on ile açabilir.
theme-not_found = Tema kataloğunda { $id } adlı bir tema yok. Son güncellemede kaldırılmış olabilir.
plugin-not_found = { $plugin_id } eklentisi bu hub'da kurulu değil ya da bu sürümüyle kurulu değil.
plugin-catalog_off = Bu hub'da topluluk eklenti kataloğu kapalı. Sahibi agora hub plugins on ile açabilir.
settings-too_large = Temalarınız Agora'nızda saklanamayacak kadar büyük (en fazla { $max } bayt). Bu tarayıcıda kalıyorlar.
rate-limited = Bir dakikada çok fazla değişiklik (en fazla { $limit }). Hiçbir şey değişmedi; biraz bekleyip yeniden deneyin.
settings-stale = Temalarınız az önce başka bir cihazda değişti (sürüm { $version }). Birleştirilip yeniden kaydedilecek.
task-pickup_off = Otomatik görev alma şu an bu ajan için geçerli değil ({ $reason }). Hiçbir görev alınmadı.
task-pickup_stale = Bu istek, hub'ın bu ajan için tuttuğu son istekten eski (numara { $committed_seq }). Hiçbir şey denenmedi.
agent-report_refused = Ajanın kendi durum bildirimi alınmadı ({ $reason }). Durumu eskisi gibi ekranından okunuyor.
update-needs_approval = Bu makine güncellenmedi: kimse güvenilen bir cihazla onaylamadı ve kendi ayarları da kendiliğinden güncellemiyor.
update-not_newer = Bu makine zaten { $current } çalıştırıyor, bu yüzden { $version } daha yeni değil ve kurulmadı.
update-signature = Bu güncelleme kurulmadı: bir imza doğrulanamadı ({ $what }).
update-manifest = Bu güncelleme kurulmadı: imzalı sürüm listesi onunla uyuşmuyor ({ $field }).
update-busy = Bu makinenin bir güncellemesi zaten sürüyor.
update-too_large = Bu güncelleme kurulmadı: program bir güncellemenin olabileceğinden büyük.
update-supervisor_too_old = Bu makine henüz yeni bir programa geçerek yeniden başlayamıyor. Agora hizmetini bir kez elle yeniden başlatın, sonra güncelleyin.
update-holder_incompatible = Bu güncelleme kurulmadı: bu makinede çalışmaya devam eden ajanları devralamadı.
update-failed_before = { $version } sürümü bu makinede daha önce başarısız oldu ve geri alındı, bu yüzden yeniden kurulmuyor.
update-not_available = Hub'da { $version } sürümü yok.
update-channel = Bu güncelleme bu makinenin izlediği { $channel } kanalından değil.
hub-record_invalid = Bu hub kaydı düzgün biçimde değil ({ $field }). Hiçbir şey değişmedi.
hub-record_untrusted = Bu hub kaydı, bu makinenin güvendiği sahip cihazlarından biri tarafından imzalanmamış ({ $device_id }). Hiçbir şey değişmedi.
hub-record_stale = Bu hub kaydı, bu makinenin tuttuğundan eski (dönem { $epoch }, kayıt { $serial }). Hiçbir şey değişmedi.
hub-record_conflict = İki farklı hub kaydı dönem { $epoch }, kayıt { $serial } olduğunu söylüyor. Bu makine, sahip daha yeni bir kayıt yayımlayana kadar elindekini tutar.
hub-record_other_group = Bu hub kaydı başka bir Agora'ya ait, bu makinenin katıldığına değil. Hiçbir şey değişmedi.
hub-superseded = O hub geride: bu makine daha yeni bir hub'ı izliyor (dönem { $epoch }), bu yüzden hub bu bağlantıda hiçbir şey sunmadı.
hub-takeover_no_record = Bu dışa aktarmada henüz hub kaydı yok, devralınacak bir şey yok. Önce eski hub'ın penceresini sahibi olarak açıp adresini onaylayın. Hiçbir şey değişmedi.
hub-takeover_not_owner = Bu makinenin terminal anahtarı ({ $device_id }) sahibin cihazlarından biri değil, bu yüzden devralmayı imzalayamaz. Önce bu makinede "agora node trust" ile güvenilir ve sahibin olarak işaretleyin. Hiçbir şey değişmedi.
hub-takeover_other_group = Bu makine, o dışa aktarmadakinden başka bir Agora'ya katılmış. Hiçbir şey değişmedi.
hub-takeover_serving = Bu makinenin hub klasöründen zaten bir hub çalışıyor. Hiçbir şey değişmedi.
hub-standby_invalid = O devralma izni düzgün biçimde değil ({ $field }). Hiçbir şey değiştirilmedi.
hub-standby_untrusted = O devralma izni, sahibin hâlâ güvenilen cihazlarından biriyle imzalanmamış ({ $device_id }). Hiçbir şey değiştirilmedi.
hub-standby_stale = O devralma izni eskimiş: o zamandan beri başka bir izin verildi ya da geri alındı (sıradaki { $serial } numaralı). Yeniden hazırlayın.
hub-standby_unknown_machine = { $node_id } makinesi bu Agora'nın bir makinesi değil (ya da kaldırılmış), bu yüzden devralmasına izin verilemez.
hub-standby_other_group = O devralma izni başka bir Agora için. Hiçbir şey değiştirilmedi.
hub-standby_not_allowed = { $node_id } makinesinin bu Agora'nın bir kopyasını tutmasına izin verilmiyor (sahip devralmasına izin vermedi ya da izni geri aldı), bu yüzden kopyalama durdu.
hub-standby_schema = Bu makinedeki Agora kopyası ({ $standby_version }), kopyaladığı Agora'dan ({ $hub_version }) farklı bir biçimde. Kopyanın yetişebilmesi için bu makinedeki Agora'yı güncelleyin.
hub-standby_behind = Bu makinedeki kopya { $behind_s } saniye geride, izin verilen { $max_s } saniyeden fazla; bu yüzden devralmadı. Hiçbir şey değiştirilmedi.
mesh-outside_agent = Ajanın Agora bağlantısını yalnızca ajanın kendisi ya da onun başlattığı bir program kullanabilir. Bu program başka bir yoldan başlatıldığı için içeri alınmadı.
internal = Bir şeyler ters gitti. Olay numarası: { $incident_id }.

chat-history_unavailable = Önceki kayıtlı konuşma kullanılamıyor.
chat-history_changed = Önceki kayıtlı konuşma değişti. Yeniden açın.
