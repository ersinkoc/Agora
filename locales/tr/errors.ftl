# Hata iletileri. Anahtar = hata kodunun noktaları tire yapılmış hâli (docs/specs/error-codes.md).

auth-unauthenticated = Giriş yapmadınız. Giriş yapıp yeniden deneyin.
auth-forbidden = Bunu yapmaya izniniz yok ({ $action }). Bu Agora'nın sahibi erişim izninizi gözden geçirebilir.
auth-device_revoked = Bu cihaz ({ $device_id }) kaldırıldı ve artık bağlanamaz. Cihazlarınızı incelemek için oturum açtığınız başka bir cihazı kullanın.
protocol-unsupported_generation = Bu sürüm uyumlu değil: sunulan { $offered }, desteklenen { $supported }. Her iki makinede de Agora'yı güncelleyip yeniden deneyin.
protocol-capability_missing = Karşı taraf { $capability } özelliğini desteklemiyor. Her iki makinede de Agora'yı güncelleyip yeniden deneyin.
protocol-invalid_message =
    { $field ->
        [resume_identity] Bu makine .agent-project.json dosyasını okuyamadı. Dosyayı kontrol edip konuşmayı sürdürmeyi yeniden deneyin.
       *[other] İstek geçerli değildi (alan: { $field }).
    }
protocol-producer_mismatch = { $node_id } makinesi başka bir adla ({ $producer_id }) kaydedilmiş olaylar gönderdi. Agora'nız bunları reddetti.
node-offline = { $node_id } makinesi bağlı değil. Makinenin açık ve ağa bağlı olduğunu, Agora'nın da o makinede çalıştığını kontrol edip yeniden deneyin.
node-unknown = Agora'nız { $node_id } makinesini tanımıyor.
node-timeout = { $node_id } makinesi zamanında yanıt vermedi. Yeniden denemeden önce bağlantıyı ve işlemin tamamlanıp tamamlanmadığını kontrol edin.
node-policy_denied = { $rule ->
        [registry_signed_start] { $kind } başlarken programını indirir. Bu yüzden başlatma isteğinin güvendiğiniz cihazlardan birinde imzalanması gerekir (penceredeki Başlat ya da terminal istemcisinde bir klasörden başlatma).
        [registry_off] Bu makinenin politikası herkese açık ajan listesindeki ajanları kapatıyor (`agents.registry`: `off`); { $kind } başlatılmadı.
        [registry_denied] Bu makinenin politikası { $kind } ajanını kapatıyor (`agents.registry.deny`).
        [policy_unreadable] Bu makinenin politika dosyası okunamıyor, bu yüzden { $kind } başlatılmadı: içindeki bir satır onu kısıtlıyor olabilir. agora doctor dosyanın adını söyler.
        [folder_create_off] Bu makinenin politikası pencereden yeni klasör açılmasına izin vermiyor (`files.folder_create`: `off`).
        [git_clone_off] Bu makinenin politikası pencereden depo klonlanmasına izin vermiyor (`git.clone`: `off`).
        [release_check_off] Agora'nın hub-policy.toml dosyası sürüm denetimini kapatıyor (`hub.releases.check` `on` değil), bu yüzden hiçbir sürüm indirilmez. `agora hub releases add SÜRÜM` bir sürümü elle saklar.
        [worktrees_not_owned] Bu makinenin ajan çalışma alanlarını tuttuğu klasör başka bir kullanıcıya ait; orada çalışma alanı açılmadı.
        [gh_read_off] Bu makinenin politikası bir projenin GitHub'ı makinenin kendi gh oturumuyla okumasına izin vermiyor (`github.gh_read`: `off`).
       *[other] { $node_id } makinesi buna izin vermiyor (kural: { $rule }).
    }
node-resource_limit =
    { $resource ->
        [disk] Bu makinenin diski dolu. Biraz yer açıp yeniden deneyin.
        [free_disk_gb] Bu makinede { $limit } GB'tan az boş disk alanı var; makine en az bu kadarını boş tutar. Biraz yer açıp yeniden deneyin.
        [windows_path] Windows ajanı başlatamadı. Proje yolu { $length } karakter uzunluğunda. Bu Windows işlemi için { $limit } karakterden kısa olmalı. Projeyi daha kısa bir yola taşıyıp tekrar deneyin.
        [open_files] Bu makinenin yerel hizmeti daha fazla dosya açamıyor (sınırı { $limit }), bu yüzden bunu yapamadı. İhtiyacınız olmayan bir ajanı durdurup yeniden deneyin.
        [terminals] Bu makinede ajan için terminal kalmadı: tüm programlar birlikte sistemin sınırına ulaştı. İhtiyacınız olmayan terminal pencerelerini kapatın ya da ajanları durdurun, sonra yeniden deneyin.
        [paused_agents] Bu makine en fazla { $limit } duraklatılmış ajan tutabilir. Bu ajanları da duraklatmak sınırı aşar. Bir seferde bir projeyi duraklatın ya da zaten duraklatılmış ajanları sürdürün veya kaldırın, sonra yeniden deneyin.
        [pauses] Bu makine aynı anda en çok { $limit } duraklatma tutar. Birindeki ajanları sürdürün, sonra yeniden deneyin.
        [processes] Bu makinede bellek az ya da yeni program başlatılamıyor, bu yüzden Git çalıştırılamadı. Biraz sonra yeniden deneyin.
       *[other] { $resource } için makine sınırına ulaşıldı (sınır: { $limit }).
    }
remote-not_hub_machine = Dışarıdan erişim yalnızca Agora'yı çalıştıran makinede değiştirilebilir, { $node_id } makinesinde değil.
workspace-unknown = Bu makine { $path } klasörünü bir ajan için oluşturmadı, orada hiçbir şey temizlemez.
project-not_found = { $project_id } projesi bulunamadı.
worktree-dirty = { $path } çalışma alanında commit edilmemiş veya Git'ten gizlenmiş değişiklikler ya da alt modüller var. Kaldırmadan önce, alt modüllerdekiler de dahil, korumak istediğiniz çalışmaları kaydedin.
worktree-exists = { $branch } dalı zaten var. Yeni çalışma alanı için başka bir dal adı seçin.
worktree-unmerged = { $branch } dalındaki değişiklikler başka hiçbir yerde kayıtlı değil. Çalışmanızı başka bir yere kaydedene kadar çalışma alanını koruyun.
agent-not_found = { $agent_id } ajanı bulunamadı.
agent-kind_unknown = { $kind } ajan türü kullanılamıyor. O makinedeki seçenekleri görmek için `agora agent kinds` çalıştırın. Bir tanımın neden atlandığını öğrenmek için `agora doctor` çalıştırın.
agent-install-index_invalid = Bu makinenin kurulabilir ajan listesi okunamıyor ya da güvendiği bir anahtarla imzalı değil, bu yüzden { $name } kurulmadı ({ $detail }).
agent-install-not_approved = { $name } kurulumu güvenilen bir cihaz tarafından onaylanmadı, bu yüzden hiçbir şey kurulmadı ({ $detail }). Kurulumu güvenilen bir cihazda inceleyin.
agent-install-approval_mismatch = { $name } kurulumunun yapacağı şey onayladıktan sonra değişti. Tekrar bakın ve yeni planı onaylayın ({ $detail }).
agent-install-download_failed = { $name } indirilemedi ({ $detail }). Bağlantıyı kontrol edip yeniden deneyin.
agent-install-checksum_mismatch = { $name } indirmesi listenin belirttiği dosya değil, bu yüzden kurulmadı ({ $detail }). Yayıncının doğrulanmış bir indirme sunmasını bekleyin.
agent-install-signature_invalid = { $name } için yayıncının imzası doğrulanamadı ({ $detail }), bu yüzden hiçbir şey kurulmadı. Yeniden denemeden önce bu makinedeki yayıncı anahtarını ve doğrulama aracını kontrol edin.
agent-install-needs_admin = { $name } kurulumu burada bir yönetici gerektiriyor ({ $detail }).
agent-install-disk_full = { $name } kurmak için yeterli boş disk alanı yok ({ $detail }). Yer açıp yeniden deneyin.
agent-install-verify_failed = { $name } indirildi ama beklendiği gibi başlamadı. Mevcut sürüm kullanılmaya devam ediyor ({ $detail }).
agent-install-timeout = { $name } kurulumu çok uzun sürdü ve durduruldu ({ $detail }). Yeniden denemeden önce kurulu sürümü kontrol edin.
agent-install-unsupported_platform = { $name } için bu makinenin sistemine uygun bir indirme yok ({ $detail }). Yayıncının desteklediği sistemleri ve kurulum seçeneklerini kontrol edin.
agent-install-unsupported_format = { $name } indirmesi bu makinenin açamadığı bir biçimde ({ $detail }). Yayıncının desteklediği sistemleri ve kurulum seçeneklerini kontrol edin.
agent-install-not_offered = { $name } bu makinenin kurulabilir ajan listesinde yok ({ $detail }).
agent-install-in_progress = { $name } bu makinede zaten kuruluyor ({ $detail }).
agent-install-revoked = { $name } adlı ajanın bu sürümü yayıncısı tarafından geri çekildi, bu yüzden kurulmadı ({ $detail }). Sunulan daha yeni bir sürümü seçin.
agent-install-downgrade = { $name } adlı ajanın bu sürümüne geri dönmeye burada izin verilmiyor ({ $detail }). Sunulan daha yeni bir sürümü seçin.
agent-update-no_updater = { $kind } için bu makinede Agora'nın çalıştırabileceği bir güncelleyici yok. Yayıncının güncelleme talimatlarına bakın.
agent-update-policy_off = Bu makinenin ayarları { $kind } ajanının pencereden güncellenmesine izin vermiyor.
agent-update-not_approved = { $kind } güncelleme onayı geçerli değil ({ $detail }). Güncellemeyi güvenilen bir cihazda yeniden inceleyin.
agent-update-approval_mismatch = { $kind } güncellemesi onayladığınızdan beri değişti, bu yüzden hiçbir şey çalıştırılmadı ({ $detail }). Güncellemeyi güvenilen bir cihazda yeniden inceleyin.
agent-update-running = { $kind } çalışıyor ({ $agents }), bu yüzden güncelleme başlamadı. Bu ajanların işlerini bitirmesini bekleyin.
agent-update-in_progress = Bu makinede başka bir kurulum ya da güncelleme sürüyor; bitince { $kind } için yeniden deneyin.
agent-update-failed = { $kind } güncellemesi başarısız oldu (çıkış kodu { $exit_code }). Yeniden denemeden önce kurulu sürümü kontrol edin.
agent-update-timeout = { $kind } güncellemesi çok uzun sürdü ve durduruldu. Yeniden denemeden önce kurulu sürümü kontrol edin.
agent-update-probe_failed = { $kind } güncelleyicisi tamamlandı, ancak Agora şu anda hangi sürümün kurulu olduğunu okuyamadı ({ $detail }). Ajanın başladığını kontrol edin.
agent-publisher_revoked = { $kind } bağdaştırıcısı { $publisher } yayıncısından geliyor; bağdaştırıcı listesi bu yayıncıya artık güvenmiyor. Bağdaştırıcıyı kaldırın veya başka bir yayıncıdan kurun.
agent-sandbox_unavailable = Bu makine ajanları kısıtlayacak şekilde ayarlı ({ $level }), ancak { $kind } burada kısıtlanamıyor; bu yüzden başlatılmadı.{ $reason ->
        [broad_write_grant] {" "}Kullanacağı bir klasöre her kullanıcı yazabiliyor.{ $where ->
            [folder] {" "}Bu, çalıştığı klasörün kendisi.
            [inside] {" "}Bu, çalıştığı klasörün içindeki { $path }.
            [elsewhere] {" "}Bu, çalıştığı klasör dışında ona verilen bir klasör (örneğin hesabı ya da bu makinenin kurallarının eklediği bir klasör).
           *[other] {""}
        }
        [control_token_reachable] {" "}Verilecek bir klasör, bu makinedeki Agora'nın sizi ajanlardan ayırmak için kullandığı anahtarı içeriyor; ajan sizin yerinize işlem yapabilirdi. Bu makinenin Agora klasörünü ajanların kullanabildiği klasörlerin dışında tutun; agora doctor hangisi olduğunu söyler.
        [label_failed] {" "}Kullanacağı bir klasör kısıtlı ajanlar için işaretlenemiyor: orada etiketini değiştiremezsiniz (D: gibi bir veri sürücüsünün varsayılan izinleri bunu vermez).{ $where ->
            [folder] {" "}Bu, çalıştığı klasörün kendisi.
            [inside] {" "}Bu, çalıştığı klasörün içindeki { $path }.
            [elsewhere] {" "}Bu, çalıştığı klasör dışında ona verilen bir klasör (örneğin hesabı ya da bu makinenin kurallarının eklediği bir klasör).
           *[other] {""}
        } Kontrol etmek için o klasörde `agora doctor` çalıştırın. Gerekirse `agora confinement prepare-folder` komutunun sonuna klasörün tam yolunu ekleyip çalıştırın.
        [protected_path_unresolved] {" "}Bu makinenin kendi Agora klasörü bulunamıyor; ajana kapalı tutulamazdı.
        [protected_path_reachable] {" "}Verilecek bir klasör bu makinenin kendi Agora dosyalarını (verilerini ya da ajan türlerini) içeriyor ya da onlara götürüyor ve bu sistem onları ajanın kullanabildiği bir klasörün içinde kapalı tutamıyor. Onları oradan taşıyın (/tmp, /var ya da /opt altına koymayın); neden bir ayarsa agora doctor hangisi olduğunu söyler. Hiçbirini söylemiyorsa, ajana verilen bir klasör başlarken onlara giden bir bağlantıydı: o bağlantıyı denetleyip kaldırın.
        [secrets_reachable] {" "}Verilecek bir klasör bu makinenin sakladığı gizli bilgileri içeriyor. O klasörü bu makinenin ajan kurallarından çıkarın.
        [writable_is_link] {" "}Kullanabileceği bir dosya ya da klasöre, yazabileceği bir yerdeki bağlantı üzerinden ulaşılıyor; o bağlantıyı kendisi yapmış olabilir. Bağlantıyı kontrol edin: siz yapmadıysanız silin. Agora böyle bağlantıları, sizin yaptıklarınızı da (bir dotfiles bağlantısı) izlemez.
        [writable_has_links] {" "}Yazabileceği bir dosyanın başka bir yerde de bir adı var (sabit bağlantı); ona yazmak orayı da değiştirirdi. O bağlantıyı silin (ya da yerine bir kopya koyun) ve yeniden başlatın. node_modules, target ve .git içindeki bağlantılar denetlenmez.
        [worktree_not_folder] {" "}Klasörü artık düz bir klasör değil (yerine bağlantı gibi bir şey konmuş).
        [window_station_refused] {" "}Bu makinenin masaüstü oturumu ona açılamadı; programlarının başlaması için bu gerekir.
        [program_folder_overlap] {" "}Yazacağı bir klasör, her kısıtlı ajana açık tutulan bir program klasörünün içinde ya da onu içeriyor, ya da bu klasörlerin listesi okunamıyor. Onları kapatmak için `agora confinement forget-programs` çalıştırın (liste okunamıyor derse, adını verdiği dosyayı silin), sonra onu yeniden başlatın.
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
agent-session_not_found = { $kind } ajanının o önceki konuşması burada açılamadı. Hiçbir şey başlatılmadı. Konuşma yalnızca yapıldığı klasörde ve hesapla sürer, ayrı bir çalışma alanında sürmez.
agent-session_in_use = Bu makinedeki bir ajan ({ $agent_id }) o konuşmayı zaten tutuyor. Hiçbir şey başlatılmadı; bunun yerine o ajana gidin.
agent-sign_in-not_pending = Bu makinede artık { $agent_id } olarak oturum açılmayı bekleyen bir şey yok: ajanı yeniden başlatın.
agent-sign_in-method_unknown = { $agent_id } ajanı { $method_id } oturum açma yöntemini sunmuyor. Ajan için gösterilen yöntemlerden birini seçin.
agent-sign_in-approval_mismatch = { $agent_id } için seçilen { $method_id } oturum açma yöntemi bu makinenin sunduğu yöntem değil, bu yüzden hiçbir şey çalıştırılmadı. Yeniden seçin.
agent-sign_in-busy = { $agent_id } için bu makinede zaten bir oturum açma sürüyor.
agent-account_unavailable = { $kind }, bu makinede onun için seçilen hesapla başlatılmadı{ $reason ->
        [no_isolation] : bu ajan türü hesapların ayarlarını birbirinden ayrı tutamıyor, bu yüzden onun için hesap seçilemez.
        [missing] : o hesap bu makinede yok ya da klasörü yok. Başka bir hesap seçin veya `agora node account use TÜR default` ile varsayılana dönün.
        [confined] : ajanlar burada kısıtlı çalışıyor ve bu makine o hesabın klasörünü kısıtlı bir ajana henüz veremiyor (bir çalışma onu hâlâ eski yerinde kullanıyor ya da sistem veya bu makinenin kurulumu buna izin vermiyor).
        [confinement] : o hesabı daha önce kısıtlı bir ajan kullandı, bu yüzden sahibi hesap klasörünü kontrol edip `agora node account trust KİMLİK` ile açıkça güven verene kadar daha gevşek kısıtlanmış bir ajan onu kullanamaz.
        [unreadable] : bu makinedeki hesap listesi okunamıyor.
        [invalid] : bu, bu makinenin bir hesabı değil.
        [removed] : bu ajanın başlatıldığı hesap bu makineden kaldırıldı, bu yüzden başka bir hesapla sürdürülmedi. Onu yeniden başlatın ve hesabını seçin.
       *[other] .
    } Onun yerine başka hiçbir şey kullanılmadı.
agent-blocked = { $reason ->
        [not_ready] { $agent_id } ajanı hâlâ başlıyor veya şu anda yazdıklarınızı alamıyor. Mesajınız gönderilmedi. Biraz sonra yeniden deneyin.
        [typed] Mesajınızın { $agent_id } ajanına ulaştığını doğrulayamadık. Yeniden göndermeden önce ajanın terminalindeki giriş kutusunu ve son mesajları kontrol edin.
        [first_run] { $agent_id } ajanı ilk açılış ekranında sizi bekliyor, bu yüzden mesaj gönderilmedi. O ekranı ajanın terminalinde yanıtlayın, sonra yeniden gönderin.
        [update] { $agent_id } ajanı güncelleme ekranında sizi bekliyor, bu yüzden mesaj gönderilmedi. Güncelleyip güncellemeyeceğinizi orada seçin, sonra yeniden gönderin.
        [box_not_empty] { $agent_id } ajanının giriş kutusunda zaten yazı var, bu yüzden mesaj gönderilmedi. Oradakini ajanın terminalinde tamamlayın ya da silin, sonra yeniden gönderin.
       *[other] { $agent_id } ajanı girdi bekliyor, bu yüzden mesaj gönderilmedi.
    }
agent-mode_unsupported = { $kind }, { $mode } modunu desteklemiyor.
agent-option_forbidden = { $kind }, { $option } seçeneğiyle başlatılmadı: { $policy ->
        [confined_only] bu makine bir ajanın sormadan çalışmasına yalnızca klasörüyle sınırlıyken izin veriyor ve burada sınırlanamazdı.
        [signature] böyle başlatmak için başlatma isteğinin cihazınızca imzalanması gerekir.
       *[other] bu makine ajanların sormadan çalışmasına izin vermiyor.
    }
agent-option_invalid = { $kind } başlatılmadı: "{ $option }" başlatma seçeneği onun sunduğu bir seçenek değil (ya da çok fazla seçenek var). Sunulan seçenekleri kontrol edip fazladan eklediklerinizi çıkarın.
agent-setting_unknown = { $kind } başlatılmadı: bu makinede "{ $setting }" adlı bir ayarı yok.
agent-setting_invalid = { $kind } başlatılmadı: "{ $setting }" için seçilen değer kabul ettiği değerlerden biri değil.
agent-option_unconfirmed = { $kind } için { $option } seçeneği ajanın sormadan çalışmasını sağlar ve bu istek bunun için onayınızı taşımıyordu. Onay sorulmaya devam etsin istiyorsanız bu seçenek olmadan başlatın.
agent-start_not_granted = Hiçbir şey başlatılmadı: bu makinenin ajanların ajan başlatma izni bunu kapsamıyor{ $reason ->
        [who] {" "}(bu ajan, ajan başlatabileceklerden biri değil).
        [kind] {" "}(bu ajan türü izinde yok).
        [folder] {" "}(bu klasör izinde yok).
        [option] {" "}(izin, ajanların sormadan çalışan ajan başlatmasına izin vermiyor).
       *[ended] {" "}(izin sona erdi).
    }
agent-start_policy = Hiçbir şey başlatılmadı: bu makine sormadan çalışan ajanlar için { $policy } olarak ayarlı ve bir ajanın başlatması bunu değiştiremez. İşlem yapmadan önce onay isteyen bir ajan seçin.
agent-start_quota = Henüz hiçbir şey başlatılmadı: { $limit ->
        [plan] bu ajan türünün planında, geçerli kullanım dönemi için izin verilen kullanım oranına ulaşıldı.
        [plan_unknown] bu türün planında ne kaldığı 10 dakikadır bilinmiyor.
        [machine] bu makine iznin verdiği kadar ajanı zaten çalıştırıyor.
        [project_hour] ajanlar bu proje için son bir saatte iznin verdiği kadar ajanı zaten başlattı.
       *[rate] bu ajan 10 saniyeden kısa süre önce bir ajan başlattı.
    }{ $retry_in_s ->
        [unknown] {""}
       *[other] {" "}Bu sınırlama { $retry_in_s } sn sonra kalkar.
    }
agent-running = { $agent_id } hâlâ çalışıyor. Önce durdurun.
node-online = { $node_id } bağlı. Yalnızca çevrimdışı bir makine unutulabilir.
agent-not_interrupted = { $agent_id } ne durduruldu ne de yarıda kaldı; ya da artık yeniden başlatılmak üzere sunulmuyor. Yeni bir ajan başlatmadan önce ajan listesini kontrol edin.
agent-session_missing = { $agent_id } kendi oturumuna devam edemiyor. Bunun yerine yeniden başlatın.
agent-folder_changed = { $agent_id } ajanının klasörü artık yok veya başka bir projeye ait. Yeniden başlatmadan önce klasörü kontrol edin ({ $path }).
# t-935: changed with the English text; needs a native read.
agent-still_running = { $reason ->
        [renamed] { $agent_id }, makinesinde Agora yeniden başlamadan önceki haliyle hâlâ çalışıyor: { $pid } numaralı işlem, ama Agora'nın yazdığından başka bir program adıyla. Agora bu yüzden onu sonlandırmıyor. O makinede { $pid } numaralı işlemi siz sonlandırın, sonra ajanı devam ettirin.
       *[other] { $agent_id }, makinesinde Agora yeniden başlamadan önceki haliyle hâlâ çalışıyor. Önce durdurun, sonra devam ettirin.
    }
agent-parent_not_running = { $agent_id } ajanını { $parent_agent_id } başlattı. Önce o ajanı devam ettirin.
agent-pausing = Buradaki ajanlar duraklatılıyor, bu yüzden şu anda yeni iş başlamaz. Durdurulmaya başlanmadılarsa duraklatmayı iptal edebilirsiniz. Başlandıysa tamamlanmasını bekleyin, sonra ajanları sürdürün.
agent-pause_open = Bu ajanlar zaten duraklatılıyor.
agent-pause_gone = Bu duraklatma bitti ya da ajanları zaten durduruluyor.
approval-expired = { $approval_id } isteğinin süresi doldu. İşleme hâlâ ihtiyacınız varsa yeniden isteyin.
approval-signature_invalid = { $approval_id } isteğine verilen yanıt doğrulanamadı.
approval-grant_required = Bu makine önce sizden izin istiyor: { $command }.
approval-scope_forbidden = Bu makine ajanların sormadan iş yapmasına izin vermiyor; yalnızca bu istek için izin verilebilir.
approval-scope_unavailable = Ajan bu istek için bu yanıtı sunmuyor. Hiçbir şey gönderilmedi; yeniden yanıtlayın.
approval-always_only_forbidden = Ajan “{ $action }” için izin istedi ve yalnızca hatırlayacağı bir yanıt sundu. Bu makine yalnızca tek seferlik yanıtlara izin veriyor, bu yüzden reddedildi.
approval-adapter_outdated = Bu ajanı Agora’nın eski bir sürümü başlattı; tek seferlik bir izni hatırlayabilir. Bu makine yalnızca tek seferlik yanıtlara izin veriyor: ajanı yeniden başlatın, sonra yanıtlayın.
# t-944: needs a native read.
approval-signature_required = Bu makine, imzanın size gösterilen işlemi ve ayrıntılarını da kapsamasını istiyor; bu cihaz ise eski yolla imzaladı. Bu uygulamayı ya da terminal istemcisini güncelleyin, sonra yeniden yanıtlayın ({ $domain }).
# t-946: needs a native read.
agent-no_reply = { $agent_id } için kopyalanacak bir yanıt yok ya da bu makine konuşmasını bulamıyor. Konuşmayı ajanın ekranında kontrol edin.
# t-946: needs a native read.
agent-reply_unsupported = Bu makine { $kind } ajanlarının yanıtlarını okuyamıyor, bu yüzden birini kopyalayamaz. Konuşmayı ajanın ekranında kontrol edin.
# t-5520: needs a native read.
agent-transcript_unavailable = { $reason ->
    [gone] Bu ajanın konuşma dosyası artık yok, bu yüzden sohbeti buradan sonra gösterilemiyor. Terminal hâlâ her şeyi gösteriyor.
    [too_long] Bu ajanın konuşma dosyasındaki bir satır okunamayacak kadar uzun, bu yüzden sohbet burada duruyor. Terminal hâlâ her şeyi gösteriyor.
    [link] Bu ajanın konuşma dosyası bir bağlantı ya da aracının kendi klasöründe değil, bu yüzden sohbeti gösterilmiyor. Terminal hâlâ her şeyi gösteriyor.
   *[other] Bu makine bu ajanın konuşma dosyasını okuyamıyor, bu yüzden sohbeti gösterilemiyor. Terminal hâlâ her şeyi gösteriyor.
}
device-unknown = Agora'nızda { $device_id } adlı bir cihazınız yok. Ayarlardaki cihaz listesini kontrol edin.
device-key_mismatch = { $device_id } cihazı başka bir anahtarla biliniyor. Ayarlardaki cihaz parmak izini makinede gösterilenle karşılaştırın.
device-untrusted = { $device_id } cihazına { $node_id } makinesinde güvenilmiyor. Ayarlardaki cihaz parmak izini makinede gösterilenle karşılaştırın.
device-signature_invalid = { $device_id } cihazı için imza doğrulanamadı. Ayarlardaki cihaz parmak izini makinede gösterilenle karşılaştırın.
device-endorsement_expired = { $device_id } cihazına güvenme izninin süresi dolmuş ya da izin çok uzun süreli.
device-not_in_scope = { $device_id } cihazına güvenme izni { $node_id } makinesini kapsamıyor.
device-revoked = { $device_id } cihazı onaylandıktan sonra kaldırıldı.
device-trust_file_unreadable = { $node_id } makinesi { $file } dosyasını okuyamıyor. Dosya düzelene kadar o makine cihazlarınızın orada imzaladıklarını reddeder, cihaz onaylayamaz ya da kaldıramaz; bu yüzden kaldırdığınız bir cihaz orada hâlâ güvenilir olabilir. O makinede dosyadaki bozuk satırı düzeltin ya da çıkarın (diğerlerini koruyun) veya dosyayı bir yedekten geri yükleyin. Dosyanın tamamını silmeyin: diğer satırları o makinenin hangi cihazlara güvendiğini ya da hangilerini dışarıda tuttuğunu belirler.
lease-held = { $path }, { $holder_agent_id } ajanının { $expires_at } saatine kadar ayırdığı bir yolla çakışıyor; ajan çalışmayı sürdürürse bu süre uzayabilir. Düzenlemeden önce ajandan rezervasyonu kaldırmasını isteyin, sonra yeniden kontrol edin.
board-unavailable = { $project_id } projesinin görev listesi şu anda kullanılamıyor. Biraz sonra yeniden deneyin. Düzelmezse bağlantıyı kontrol edin ve görev listesini saklayan makinede agora doctor çalıştırın.
board-not_saved = { $project_id } projesinin görev listesi bu makinede kaydedilemedi, bu yüzden hiçbir şey değişmedi. Makinedeki boş disk alanına bakın.
board-full = { $limit ->
        [shared_active] { $project_id } projesinin ortak görev listesinde { $count } / { $max } kart var. Arşivlemeye yetecek kadar kart bitmedi. Önce birkaç kartı bitirin ya da arşivleyin.
        [shared_archive] { $project_id } projesinin ortak görev listesi arşivinde başka kartların hâlâ başvurduğu { $count } / { $max } kart var. Yeni kart arşivlemek için önce bu bağlantıları kaldırın.
        [legacy_join] { $project_id } projesinin ortak görev listesinde eski makinelerin hâlâ aktardığı kartlarla birlikte { $count } kart var. Sınır { $max } kart. O makineleri güncelleyin ya da bazı kartları bitirin.
        [store_cards] Bu makinenin kendi görev listelerinde { $count } / { $max } kart var. Yer açmak için bazı kartları bitirin.
        [store_bytes] Bu makinenin kendi görev listeleri { $count } / { $max } bayt kullanıyor. Büyük kartları kısaltın ya da bitirin.
        [team_storage] Bu makine { $project_id } için başka bir ekip ya da akış saklayamıyor. Deposu dolu.
        [id] { $project_id } projesinin görev listesinde verilecek kart numarası kalmadı.
       *[other] { $project_id } projesinin görev listesi dolu.
    }
board-not_allowed = Başkaları da bu Agora'yı kullanıyor, bu yüzden ajanlar yalnızca bazı makineleri ve ajanları görebilir. Sahibi bu ayarı değiştirebilir.
board-recover_not_needed = { $project_id } projesinin görev listesi okunabiliyor. Kurtarılacak bir şey yok.
board-recover_mismatch = { $project_id } projesinin görev listesinin kayıtlı kopyası indirdiğiniz kopyayla eşleşmiyor. Hiçbir şey değiştirilmedi. Önce kopyayı yeniden indirin.
mesh-recipient_unknown = { $to } adında bir ajan veya kanal yok.
mesh-recipient_remote = { $to } bu makinedeki bir ajan değil; sorular yalnızca buradaki ajanlara ulaşır. Başka bir makineye ulaşmak için mesaj gönderin.
mesh-rate_limited = Çok fazla istek gönderildi. Yeniden denemeden önce biraz bekleyin.
mesh-body_too_large = Mesaj çok büyük (sınır: { $limit }). Bunun yerine bir referans gönderin.
mesh-bad_argument = { $name } bağımsız değişkeni eksik ya da türü yanlış.
mesh-too_many_refs = Çok fazla referans var (sınır: { $limit }).
mesh-too_many_asks = Yanıt bekleyen çok fazla soru var (sınır: { $limit }). Sorulardan birinin kapanmasını bekleyin.
mesh-remote_helpers_off = Başka makinelerde ajan başlatma kapalı. Agora'nızın sahibi bunu açabilir.
share-refused = Bu makine o paylaşılan öğeyi ajanlarına vermiyor ({ $reason }).
share-secret_missing = Bu makinede paylaşılan MCP sunucusunun gerektirdiği { $secret } sırrı yok.
share-unknown = Agora'nızda { $name } adlı paylaşılan bir öğe yok. Paylaşılan öğeler listesindeki adı kontrol edin.
mesh-timeout = Zamanında yanıt gelmedi. Tekrar sormadan önce sonradan bir yanıt gelip gelmediğini kontrol edin.
mesh-folder_not_allowed = Yardımcı yalnızca isteyen ajanın kendi klasöründe çalışabilir: { $folder } bunun dışında.
mesh-helper_limit = Ajan şu anda başka bir yardımcı başlatamaz (sınır: { $limit }). { $rule ->
        [depth] Bir yardımcı kendi yardımcılarını başlatamaz.
        [pending] Başka bir başlatma hâlâ yanıtınızı bekliyor.
        [prompt] İlk istemi çok uzun.
       *[other] Çalıştırabileceği en fazla yardımcı sayısına ulaştı.
    }
mesh-unavailable = Ajanlar arasındaki bağlantı şu anda bu işlem için kullanılamıyor. Biraz sonra yeniden deneyin. Düzelmezse makinenin bağlantısını kontrol edin ve orada agora doctor çalıştırın.
mesh-inbox_full = { $to } ajanının gelen kutusu okunmamış mesajlarla dolu. Hiçbir şey gönderilmedi. Ajan birkaçını okuduktan sonra yeniden deneyin.
mesh-start_denied = Başlatma reddedildi ({ $approval_id }).
task-not_found = { $task_id } görevi bulunamadı.
task-not_open = { $task_id } görevi için şu anda bu işlem yapılamıyor. Görev listesini yenileyip görevin durumunu kontrol edin.
board-subtasks_unavailable = { $project_id } projesinin görev listesinde alt görevler kullanılamıyor. Ayrı bir görev oluşturun.
task-subtask_limit = Alt görev sınırı { $limit }. Ayrı bir görev oluşturun.
task-review_stale = { $task_id } görevinin bu incelemesi değişti. Güncel raporu açıp tekrar deneyin.
task-review_pending = { $task_id } görevi hâlâ İnceleme'de bekliyor. İncelemeyi kapatmadan önce orada bekleyen görevleri kabul edin ya da geri gönderin.
task-finish_stale = { $task_id } görevi siz taşırken değişti. Tekrar bakıp yeniden deneyin.
task-finish_has_open_subtasks = { $task_id } görevinin bitmemiş alt görevleri var. Önce onları bitirin ya da arşivleyin.
# ADR-0155: needs a native read.
task-reviewer_is_author = Bu ajan { $reviews } görevi üzerinde çalıştı, bu yüzden onu inceleyemez. { $task_id } görevini başka bir ajana verin.
task-blocked = { $task_id } görevi { $depends_on } görevini bekliyor.
task-not_owner = Ajan şu anda { $task_id } görevini üstlenmiş değil. Görevin kimde olduğuna görev listesinden bakın.
task-checkpoint_missing = { $task_id } görevinde onu yürüten ajanın bir ara kaydı yok, bu yüzden görev devredilmedi. Önce ajandan bir ara kayıt oluşturmasını isteyin.
task-checkpoint_ref_locked = { $task_id } görevi devredilmedi: diğer makinedeki Git kilidi, { $path }, çalışmanın alınmasını engelledi. O makinede Git'in işini bitirmesini bekleyip yeniden deneyin. Kilit dosyasını yalnızca hiçbir Git işleminin onu kullanmadığından eminseniz kaldırın.
task-checkpoint_unchecked = { $reason ->
    [timeout] { $task_id } görevi devredilmedi: diğer makine proje kopyasını zamanında denetleyemedi. Hiçbir şey değişmedi. Yeniden deneyin.
   *[other] { $task_id } görevi devredilmedi: diğer makine proje kopyasını denetleyemedi. Hiçbir şey değişmedi. Yeniden deneyin.
}
task-checkpoint_unreachable = { $task_id } görevi devredilmedi: diğer ajanın proje kopyasında henüz { $missing } yok. Diğer kopyanın güncellenmesini bekleyip yeniden deneyin.
task-leases_held = { $task_id } görevi devredilmedi. Görevi üstlenen ajanın ayırdığı dosyalar var ({ $paths }). Ajanın rezervasyonları kaldırmasını bekleyin.
task-transfer_reused = { $task_id } görevi devredilmedi: bu istek daha önce başka bir devir için kullanıldı. Yeni bir devir başlatmadan önce görevin kimde olduğunu kontrol edin.
# ADR-0155: needs a native read.
team-joining = { $project_id } projesinin ekibi ortak görev listesine taşınıyor. Biraz sonra tekrar deneyin.
team-not_leader = Bunu yalnızca { $project_id } projesinin lideri, sahibinin izniyle yapabilir.
team-grant_expired = { $project_id } projesinde liderin izninin süresi doldu. Sahip izni yenileyebilir.
team-grant_refused = { $reason ->
    [policy] Bu makine { $project_id } projesinin liderinin verdiği görevleri almıyor.
    [skip_permissions] { $project_id } projesinin lideri, sormadan çalışan bir ajana görev veremez.
    [version] Liderin { $project_id } projesindeki izni bu makinenin bildiğinden eski, bu yüzden kullanılmadı.
   *[other] Bu makine liderin { $project_id } projesindeki iznini doğrulayamadı, bu yüzden kullanılmadı.
}
lease-not_found = { $lease_id } dosya rezervasyonu bulunamadı. Hangi dosyaların hâlâ ayrılmış olduğunu kontrol edin.
lease-invalid_path = { $path } için rezervasyon yapılamaz.
files-not_found = { $path } bulunamadı.
files-too_large = { $path } çok büyük (sınır: { $limit }).
files-outside_root = { $path } proje klasörünün dışında.
files-secret = { $path } gizli bir dosya ve gösterilmez.
files-folder_exists = { $path } adında bir şey zaten var, bu yüzden yeni klasör oluşturulmadı. Başka bir ad seçin.
files-folder_name = { $reason ->
    [empty] Yeni klasöre bir ad verin.
    [too_long] { $name } bir klasör adı için çok uzun.
    [separator] Klasör adında / ya da \ olamaz.
    [dot] { $name } klasör adı olarak kullanılamaz.
   *[other] Bu makine { $name } adını klasör adı olarak kabul etmiyor.
}
git-clone_address = { $reason ->
    [empty] Deponun adresini girin.
    [option] Depo adresi - ile başlayamaz.
    [userinfo] Adresten kullanıcı adını ve parolayı çıkarın. Makine sunucuya kendi kimlik bilgileriyle bağlanır.
   *[other] https:// ya da ssh:// ile başlayan bir adres, git@sunucu:sahip/depo ya da GitHub için sahip/depo kullanın.
}
git-clone_auth = Bu makine { $host } sunucusuna giriş yapamadı. Bu makinede { $host } için giriş yapın, sonra yeniden klonlayın.
git-clone_failed = { $detail ->
    [timeout] Klonlama 30 dakikadan uzun sürdü ve durduruldu.
    [cancelled] Klonlama iptal edildi.
    [start] Bu makinede git başlatılamadı.
    [interrupted] Agora bu makinede durduğunda klonlama yarıda kaldı. Klasöre bir şey konmadı; yeniden klonlayın.
    [place] Klonlama bitti ama klasörüne konamadı, bu yüzden orada bir şey bırakılmadı. Klasörü kontrol edip yeniden klonlayın.
   *[other] Klonlama başarısız oldu (çıkış kodu { $exit_code }).
}
git-clone_target = { $reason ->
    [not_folder] { $path } bir dosya, bu yüzden oraya klonlanmadı.
   *[other] { $path } boş değil, bu yüzden oraya klonlanmadı.
}
github-binding_read_only = Bu proje GitHub'ı bir makinenin kendi GitHub girişiyle okuyor; bu giriş yalnızca okur. GitHub'da işlem yapmak için bir GitHub App bağlayın.
github-gh_missing = Bu makinede GitHub CLI (gh) bulunamadı. Kurun, gh auth login çalıştırın, sonra yeniden deneyin.
github-gh_logged_out = Bu makinedeki GitHub CLI github.com'a giriş yapmamış. Orada gh auth login çalıştırın, sonra yeniden deneyin.
github-remote_not_github = { $reason ->
    [none] Projenin bu makinedeki klasörünün origin uzak deposu yok, bu yüzden okunacak bir GitHub deposu yok.
   *[other] Projenin bu makinedeki klasörü GitHub'ı değil, { $host } sunucusunu gösteriyor.
}
github-repository_mismatch = Projenin bu makinedeki klasörü seçtiğiniz depoyu değil, { $repository } deposunu gösteriyor. Hiçbir şey bağlanmadı. Bu klasör için seçilen depoyu kontrol edin.
adapter-signature_invalid = { $package } paketi doğrulanamadı.
adapter-crashed = { $kind } beklenmedik şekilde durdu (çıkış kodu { $exit_code }).
adapter-agent_exited = { $stage ->
        [turn] Ajan çalışırken kapandı (çıkış kodu { $exit_code }). Yeniden başlatın. Son çıktısı: { $stderr_tail }
       *[other] Ajan hazır olmadan kapandı (adım { $stage }, çıkış kodu { $exit_code }). Yeniden başlatın. Son çıktısı: { $stderr_tail }
    }
adapter-agent_refused = Ajan başlamayı reddetti (adım { $stage }).
adapter-option_refused = Ajan { $id } seçeneğine geçmedi. Ajanın şu anda sunduğu seçenekleri kontrol edin.
adapter-permission_unanswerable = Ajan “{ $action }” için izin istedi ama izin vermenin bir yolunu sunmadı, bu yüzden reddedildi. Ajandan görevi başka bir yolla tamamlamasını isteyin.
adapter-no_answer = { $call ->
        [approval] { $kind } yanıtınızı { $waited_ms } ms içinde almadı. İstek hâlâ açık: biraz bekleyip yeniden yanıtlayın.
        [session] { $kind }, harekete geçmeden önce sorup sormadığını { $waited_ms } ms içinde bildirmedi ve bu makine yalnızca soran ajanlara izin veriyor; bu yüzden ona hiçbir şey gönderilmedi.
       *[prompt] { $kind } isteğinizi { $waited_ms } ms içinde onaylamadı. Biraz bekleyin. Gelişme yoksa yeniden gönderin.
    }
pair-closed = Bu Agora şu anda yeni makine kabul etmiyor. Onu çalıştıran makinede `agora pair open` çalıştırın, sonra yeniden deneyin.
pair-limit = Çok fazla eşleştirme denemesi. { $seconds } saniye sonra yeniden deneyin.
pair-expired = Eşleştirme çok uzun sürdü ve iptal edildi. Yeni bir eşleştirme isteği başlatın.
pair-mismatch = Eşleştirme doğrulanamadı ve iptal edildi.
pair-denied = Sahibi isteği reddetti.
pair-unknown = Bu eşleştirme yok ya da sona erdi. Yeni bir eşleştirme isteği başlatın.
pair-state = Eşleştirme o adımda olmadığı için iptal edildi ({ $state }). Yeni bir eşleştirme isteği başlatın.
pair-insecure_transport = Bu şekilde oturum açmak için Agora'nıza güvenli bir bağlantı (HTTPS) gerekir.
pair-name_unverified = { $name } adresi doğrulanamadı. Hiçbir şey kaydedilmedi.
pair-names_missing = Agora'nızın sertifikası yeni makinenin kullanacağı adreslerle karşılaştırılamadı ({ $reason }: { $names }). Eşleştirme kapalı kaldı. Hizmeti `agora hub run` ile başlatıyorsanız sonraki başlatmada her adres için `--name ADRES` ekleyin. Normal kurulumda `agora --listen ADRES:PORT` ile ayarlanan ağ adresini kontrol edin.
pair-discovery_unconfirmed = Bulunan bir Agora'ya katılmadan önce onu terminalden doğrulayın. Hiçbir şey kaydedilmedi. Bir terminalde `agora join` çalıştırın veya adresi verin: `agora join 192.168.1.20:7443`.
pair-ca_mismatch = Sertifika yetkilisi doğruladığınız parmak iziyle eşleşmedi. Bu makine katılmadı. Devam etmeyin. Adresi ve parmak izini Agora'nızın çalıştığı makinedekilerle karşılaştırın.
preview-port_refused = { $port } numaralı port önizlenemez ({ $reason }). Önizlenecek program bu makinenin kendi adresinde çalışmalı. Port, Agora'nın kullandığı ya da makine sahibinin engellediği portlardan biri olamaz. Makine sahibi ayrıca izin vermediyse port numarası en az 1024 olmalı.
preview-limit = Bu makine izin verilen en çok önizlemeye ulaştı ({ $limit }). Önce birini kapatın.
preview-expired = { $forward_id } önizlemesi sona erdi. Devam etmek için yeniden açın.
preview-unknown = Bu makinede { $forward_id } adlı bir önizleme yok. Sunucu hâlâ çalışıyorsa aynı port için yeni bir önizleme açın.
preview-unavailable = Önizlemeler Agora'nızda kendilerine ait bir adres gerektirir. Bu kurulumda kullanılamıyor ({ $reason }). Sahibinden önizleme adresini ve portları kontrol etmesini isteyin.
open_url-refused = { $reason ->
        [address] Bu adres önerilemez: yalnızca kullanıcı adı veya parola içermeyen, en fazla 2 KiB uzunluğunda http ve https adresleri açılabilir.
        [rate] Bu ajan son bir dakikada 3 adres açmak istedi. Bir dakika bekleyip yeniden deneyin.
        [token] Bu açma isteği ajanın çalışmasına ait belirteçle gelmedi, bu yüzden önerilmedi.
        [process] Bu açma isteği ajandan veya onun başlattığı bir programdan gelmedi, bu yüzden önerilmedi.
        [disabled] Bu makine bağlantıları kendisi açıyor, bu yüzden adres pencerede önerilmedi.
        [expired] Bu adres artık önerilmiyor: bir ajanın önerisi 10 dakika sonra sona erer. Ajandan adresi yeniden açmasını isteyin.
       *[other] Adres önerilmedi.
    }
browser-gone = Bu tarayıcı zaten kapanmış. Yeni bir tarayıcı oturumu açın.
agent-option_unknown = Ajanın bu değerle { $id } adlı bir ayarı yok. Ajanın şu anda sunduğu seçenekleri kontrol edin.
agent-queue_full = Bu ajan veya makinesi için sıra dolu (sınır: { $limit }). Biraz bekleyip yeniden deneyin.
agent-run_changed = Ajanın çalışması değişti. Hedefi yeniden seçin.
agent-prompt_unsupported = Bu ajan gözden geçirilmiş Önizleme geri bildirimi alamıyor. Geri bildirim alabilen başka bir ajan seçin.
agent-input_conflict = Bu geri bildirim kimliği başka bir gönderime ait. Tekrar göndermeden önce konuşmayı kontrol edin.
agent-input_unknown = Bu geri bildirimin sonucunu doğrulayan bir teslimat kaydı yok. Tekrar göndermeden önce konuşmayı kontrol edin.
agent-approval_needed = Bu seçim ajanın sormadan çalışmasını sağlar. Önce onayınız gerekiyor ({ $approval_id }). Henüz bir şey değişmedi.
enroll-renew_refused = Bu makine sertifikasını yenileyemedi ({ $reason }). Mevcut sertifika korunur. İptal edilirse veya süresi dolarsa Agora'nıza yeniden katılın.
task-dispatch_limited = Son bir dakikada ajanlara { $limit } kez görev vermeyi denediniz. Biraz bekleyip yeniden deneyin.
# t-935: changed with the English text; needs a native read.
agent-program_missing = { $kind } başlamadı: bu makine { $program } programını PATH içinde bulamıyor. Programı bu makineye kurun ya da o makinedeki Agora'yı { $program } komutunun çalıştığı bir terminalden başlatın.
agent-node_restart_needed = { $kind } başlamadı: bu makinedeki Agora çalışırken güncellendi, bu yüzden kısıtlı ajanlar kendi ad alanlarını alamıyor. Agora'yı yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmeti), sonra ajanı yeniden başlatın.
agent-keeper_late = { $since ->
    [long] Bu yapılmadı: bu makine iki dakikadan uzun süredir ajan başlatıp durduramıyor. Ajanları çalışmaya devam ediyor. Böyle kalırsa orada agora down --agents çalıştırın: bütün ajanlarını sonlandırır. Sonra agora çalıştırın.
   *[other] Bu yapılmadı: bu makine şu anda yavaş, ajan başlatıp durduramıyor. Ajanları çalışmaya devam ediyor. Birazdan yeniden deneyin.
  }
theme-catalog_off = Agora'nızda topluluk tema kataloğu kapalı. Sahibi agora hub themes on ile açabilir.
theme-not_found = Tema kataloğunda { $id } adlı bir tema yok. Son güncellemede kaldırılmış olabilir. Güncel listeden bir tema seçin.
plugin-not_found = Agora'nızda { $plugin_id } eklentisinin bu sürümü kurulu değil.
plugin-catalog_off = Agora'nızda topluluk eklenti kataloğu kapalı. Sahibi agora hub plugins on ile açabilir.
settings-too_large = Bu ayarlar Agora'nızda saklanamayacak kadar büyük (en fazla { $max } bayt). Kaydedilen ayarların miktarını azaltıp yeniden deneyin.
rate-limited = Çok fazla istek gönderildi (sınır: { $limit }). Biraz bekleyip yeniden deneyin.
settings-stale = Bu ayarlar bu arada başka bir yerde değişti (sürüm { $version }). Yeniden denemeden önce güncel ayarları kontrol edin.
task-pickup_off = Otomatik görev alma şu an bu ajan için geçerli değil ({ $reason }). Hiçbir görev alınmadı.
task-pickup_stale = Bu istek, bu ajan için kaydedilen son istekten daha eski (numara { $committed_seq }). Hiçbir işlem yapılmadı.
agent-report_refused = Ajanın kendi durum bildirimi alınmadı ({ $reason }). Durumu eskisi gibi ekranından okunuyor.
agent-ask_refused = { $reason ->
        [host_unconfirmed] Ajan yanıtınızı aldığını doğrulamadı. Yeniden yanıtlamadan önce sonucu ajanın terminalinden kontrol edin.
        [host] Ajan yanıtınızı reddetti. İsteği ajanın terminalinde kontrol edin.
       *[other] Ajanın sorusu bu pencereye getirilmedi ({ $reason }). Soruyu ajanın terminalinde yanıtlayın.
    }
approval-answered_elsewhere = { $approval_id } isteği artık burada yanıtlanamıyor. Sonucu ajanın terminalinden kontrol edin.
update-needs_approval = Bu makine güncellenmedi: kimse güvenilen bir cihazla onaylamadı ve kendi ayarları da kendiliğinden güncellemiyor.
update-not_newer = Bu makine zaten { $current } çalıştırıyor, bu yüzden { $version } daha yeni değil ve kurulmadı.
update-signature = Bu güncelleme kurulmadı: bir imza doğrulanamadı ({ $what }). Yeniden denemeden önce doğrulanmış bir sürüm bekleyin.
update-manifest = Bu güncelleme kurulmadı: imzalı sürüm listesi onunla uyuşmuyor ({ $field }). Yeniden denemeden önce doğrulanmış bir sürüm bekleyin.
update-busy = Bu makinenin bir güncellemesi zaten sürüyor.
update-too_large = Bu güncelleme kurulmadı: program bir güncellemenin olabileceğinden büyük.
update-supervisor_too_old = Bu makine henüz yeni bir programa geçerek yeniden başlayamıyor. Agora hizmetini bir kez elle yeniden başlatın, sonra güncelleyin.
update-holder_incompatible = Bu güncelleme kurulmadı: bu makinede çalışmaya devam eden ajanları devralamadı.
update-failed_before = { $version } sürümü bu makinede daha önce başarısız oldu ve geri alındı, bu yüzden yeniden kurulmuyor. Hangi yeni sürümlerin mevcut olduğunu kontrol edin.
update-not_available = Agora'nızda { $version } sürümü yok. Hangi yeni sürümlerin mevcut olduğunu kontrol edin.
update-channel = Bu güncelleme bu makinenin izlediği { $channel } kanalından değil. O kanaldan bir sürüm seçin.
update-feed_unreachable = Agora'nız yeni bir sürümü denetleyemedi { $status ->
        [signature] (sürüm listesinin imzası doğrulanamadı).
        [manifest] (sürüm listesi okunamadı).
        [http] (sürüm sitesi bir hatayla yanıt verdi).
       *[unreachable] (sürüm sitesine ulaşılamadı).
    }
update-hub_not_newer = Agora'nız yeniden başlatılmadı: { $version } sürümünü çalıştırıyor ve makinesindeki program, sakladığı daha yeni bir sürüm değil.
update-hub_put_back = Agora'nız { $version } zamanında başlamadı, bu yüzden önceki sürüm geri kondu.
node-restart_too_soon = Yeniden başlatılmadı: 2 dakikadan kısa süre önce başladı. { $retry_after_s } saniye sonra yeniden deneyin.
flow-not_enabled = { $reason ->
        [giving] Akış bu kartı bir ajana veriyor. Önce bu görev için akışı durdurun.
       *[other] Bu projede açık bir akış yok.
    }
flow-budget_spent = Akış duraklatıldı: { $limit ->
        [tasks] alabileceği kadar görev aldı.
        [steps] bir görev, geçebileceği kadar adımdan geçti.
        [checks] proje bu saat çalıştırabileceği kadar denetim çalıştırdı.
       *[time] süresi doldu.
    } Devam etmesi için yeniden açın.
flow-policy_off = { $policy ->
        [give] Bu makine bir akışın ajanlarına iş vermesine izin veriyor, ama akışın denetimlerini çalıştırmıyor.
        [skip_permissions] Akış, sormadan çalışan bir ajana iş veremez.
       *[off] Bu makine akışlara katılmıyor.
    } Bu adımı kabul eden bir ajan ve makine seçin.
flow-check_refused = Bu makine akışın denetimini çalıştırmadı{ $reason ->
        [signature] : akışın imzası güvenilen cihazlarınızla doğrulanamadı.
        [expired] : akış sona erdi.
        [step] : akışta böyle bir denetim yok.
        [checkout] : ajan görevin klasöründe çalışmıyor.
        [busy] : bu ajanın bir denetimi zaten çalışıyor.
       *[other] .
    }
flow-check_timeout = Akışın denetimi { $limit_s } saniyeden uzun sürdü ve durduruldu. Yeniden çalıştırmadan önce denetimin çıktısını inceleyin.
job-limit = Bu ajan veya makine için zaten { $limit } iş bekliyor, daha fazlası bekleyemez. Bir işin başlamasını ya da sıradan çıkmasını bekleyin.
job-unknown = Bu işe buradan ulaşılamıyor: iş bitmiş, bu kimlikle bir iş yok ya da iş başka bir ajana ait. İş listesini kontrol edin.
job-not_yours = Bu iş başka bir ajana ait.
job-refused = { $reason ->
        [agent_restart_needed] Bu makine ajanın nasıl başlatıldığını saklamamış, bu yüzden onun için iş çalıştıramıyor. Ajanı yeniden başlatın, sonra işi yeniden gönderin.
       *[other] Bu iş burada istendiği gibi çalışamaz ({ $reason }).
    }
attach-too_large = Bu görsel çok büyük: bir görsel için ya da bir ajanın tuttuğu tüm görseller için en çok { $limit } MB olabilir. Daha az veya daha küçük görseller deneyin.
attach-too_many = { $limit ->
        [16] Bu ajana aynı anda { $limit } görsel yükleniyor. Birinin yüklenmesi bitince yeniden deneyin.
        [64] Bu ajanda zaten { $limit } görsel var. Daha fazlasını göndermek için başka bir ajan başlatın.
       *[other] Bir mesaja en çok { $limit } görsel eklenebilir.
    }
attach-type_unsupported = Yalnızca PNG, JPEG, GIF ve WebP görselleri eklenebilir.
attach-unknown = Bu mesajın bir görseli eksiksiz alınmadı ya da artık saklanmıyor. Yeniden ekleyin.
flow-stale_version = Akış, bu gönderildikten sonra değişti. Yeniden bakın.
flow-overlap = Bu akış, zaten çalışan { $flow } ile aynı görevleri alabilir (adım: { $step }). İki akışa farklı etiketler verin.
flow-too_many = Bu projede zaten { $limit } akış çalışıyor. Birini durdurun ya da birinin yerine bu akışı koyun.
flow-needs_review = { $flow } akışı bir inceleme istiyor ({ $step } adımı). İncelemeyi kapatmadan önce akışı durdurun ya da o adım olmadan yeniden kurun.
hub-record_invalid = Agora'nız için kayıtlı adreste geçersiz bir alan var ({ $field }). Hiçbir şey değişmedi.
hub-record_untrusted = Agora'nız için kayıtlı adres, sahibinin bu makinenin güvendiği bir cihazıyla imzalanmamış ({ $device_id }). Hiçbir şey değişmedi.
hub-record_stale = Bu makinede Agora'nız için daha yeni bir adres kayıtlı (sunulan dönem { $epoch }, kayıt { $serial }). Hiçbir şey değişmedi.
hub-record_conflict = Agora'nız için iki kayıtlı adres aynı dönemi ve kayıt numarasını bildiriyor: dönem { $epoch }, kayıt { $serial }. Sahibi daha yeni bir kayıt yayımlayana kadar bu makine elindekini kullanır.
hub-record_other_group = Kayıtlı adres başka bir Agora'ya ait. Hiçbir şey değişmedi.
hub-superseded = Bu makine Agora'nızın daha yeni adresini izliyor (dönem { $epoch }). Önceki makine bağlantıyı reddetti.
hub-takeover_no_record = Dışa aktarılan dosyada Agora'nızın adresi kayıtlı değil. Devralmak için önce mevcut makinede sahibi olarak oturum açıp adresini doğrulayın. Hiçbir şey değişmedi.
hub-takeover_not_owner = Bu terminal ({ $device_id }) devralmayı imzalayamıyor. Dışa aktarılan kayıtlarda Agora sahibine ait bir terminal kullanın. Yalnızca bu makinedeki güven kaydı eksikse sahibi anahtarı doğrulayıp burada `agora node trust CİHAZ_KİMLİĞİ ONALTILIK_AÇIK_ANAHTAR` komutunu kullanabilir. Hiçbir şey değişmedi.
hub-takeover_other_group = Bu makine, o dışa aktarmadakinden başka bir Agora'ya katılmış. Hiçbir şey değişmedi.
hub-takeover_serving = Agora'nız bu veri klasöründen zaten çalışıyor. Hiçbir şey değişmedi.
hub-standby_invalid = O devralma izni düzgün biçimde değil ({ $field }). Hiçbir şey değiştirilmedi.
hub-standby_untrusted = O devralma izni, sahibin hâlâ güvenilen cihazlarından biriyle imzalanmamış ({ $device_id }). Hiçbir şey değiştirilmedi.
hub-standby_stale = O devralma izni eskimiş: o zamandan beri başka bir izin verildi ya da geri alındı (sıradaki { $serial } numaralı). Yeniden hazırlayın.
hub-standby_unknown_machine = { $node_id } makinesi bu Agora'nın bir makinesi değil (ya da kaldırılmış), bu yüzden devralmasına izin verilemez.
hub-standby_other_group = O devralma izni başka bir Agora için. Hiçbir şey değiştirilmedi.
hub-standby_not_allowed = { $node_id } makinesinin bu Agora'nın bir kopyasını tutmasına izin verilmiyor (sahip devralmasına izin vermedi ya da izni geri aldı), bu yüzden kopyalama durdu.
hub-standby_schema = Bu makinedeki Agora kopyası ({ $standby_version }), kopyaladığı Agora'dan ({ $hub_version }) farklı bir biçimde. Kopyanın yetişebilmesi için bu makinedeki Agora'yı güncelleyin.
hub-standby_behind = Bu makinedeki kopya { $behind_s } saniye geride, izin verilen { $max_s } saniyeden fazla; bu yüzden devralmadı. Hiçbir şey değiştirilmedi.
hub-lease_lapsed = Agora'nız makinelerinin çoğuna ulaşamıyor, bu yüzden yalnızca bir makinenin hizmet verdiğinden emin olmak için duraklatıldı. Makinelerin çoğu geri gelir gelmez yeniden hizmet verir. Ajanlarınız çalışmaya devam ediyor.
hub-event_divergent = Agora'nız bu makineden gelen bir güncellemeyi (numara { $seq }) saklayamadı: o numarayla farklı bir güncelleme zaten var. Yeniden göndermek işe yaramaz, bu yüzden bu makine yeniden bağlanmadan önce bekliyor.
mesh-outside_agent = Ajanın Agora bağlantısını yalnızca ajanın kendisi ya da onun başlattığı bir program kullanabilir. Bu program başka bir yoldan başlatıldığı için içeri alınmadı. Komutu ajanın kendi terminalinde çalıştırın.
internal = Bir şeyler ters gitti. Olay numarası: { $incident_id }. Sorunu bildirirken bu numarayı da iletin.

chat-history_unavailable = Önceki kayıtlı konuşma kullanılamıyor.
chat-history_changed = Önceki kayıtlı konuşma değişti. Yeniden açın.
