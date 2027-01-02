# Terminal istemcisi (ADR-0043). Arayüz sözlüğü: makine, "Sizi bekliyor", "Bitti" (docs/ux/visual-language.md).
tui-connecting = { $hub } adresine bağlanılıyor…
tui-lost = { $hub } ile bağlantı koptu. Yeniden deneniyor…
tui-no-answer = { $hub } yanıt vermiyor. Yeniden deneniyor…
tui-kept-off = macOS `agora`yı yerel ağınızdan uzak tutuyor. Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da izin verin. { $hub } yeniden deneniyor…
tui-session-ended-local = Oturumunuz kapatıldı. Yeniden oturum açmak için “agora tui” komutunu çalıştırın.
tui-session-ended = Oturumunuz kapatıldı. Yeniden oturum açmak için Agora’nızın çalıştığı makinede “agora hub login” komutunu çalıştırın ve yeni kodla “agora tui” komutunu başlatın.
# t-935: changed with the English text; needs a native read.
tui-signin-failed-local = Bu makinedeki Agora'da oturum açılamadı. `agora` komutunu yeniden çalıştırın; `agora status` çalışıp çalışmadığını ve günlüğünün yerini gösterir.
# t-935: changed with the English text; needs a native read.
tui-signin-failed = Agora'nız kodu kabul etmedi. "agora hub login" ile yeni bir kod alın.
# t-6158: needs a native read.
tui-password-prompt = { $hub } için ekran parolası (yazarken gösterilmez):
# t-6158: needs a native read.
tui-password-needs-terminal = Bu Agora ekran parolasını soruyor ve parola yalnızca bir terminalde yazılabilir. Komutu bir terminalde yeniden çalıştırın; hiçbir şey gönderilmedi.
# t-6158: needs a native read.
tui-signin-failed-password = Agora'nız kodu ya da ekran parolasını kabul etmedi. Kod yanlış, süresi dolmuş ya da kullanılmış olabilir ("agora hub login" yenisini verir) veya parola yanlış olabilir.
# t-6158: needs a native read.
tui-signin-too-many = Bu makineden çok fazla yanlış deneme oldu. { $minutes } dakika sonra "agora hub login" ile alacağınız yeni bir kodla yeniden deneyin.
# t-6158: needs a native read.
tui-signin-too-many-unsaid = Bu makineden çok fazla yanlış deneme oldu. En az bir dakika bekleyin (her yeni yanlış deneme bekleme süresini bir saate kadar uzatır), sonra yeni bir kodla yeniden deneyin.
# t-935: changed with the English text; needs a native read.
tui-need-hub = Agora'nızın nerede olduğunu belirtin: bu komutu onun çalıştığı makinede çalıştırın ya da --hub ADRES:PORT --ca DOSYA --code KOD verin. Henüz Agora'nız yoksa burada kurmak için `agora` çalıştırın.
tui-quit-hint = Çıkmak için Ctrl-C
tui-header = Agora · { $total } makineden { $online } tanesi çevrimiçi · { $agents } ajan çalışıyor
tui-attention = Sizi bekliyor
tui-nothing-waiting = Sizi bekleyen bir şey yok.
tui-asks = { $agent } soruyor: { $action }
tui-asks-start = { $node } üzerindeki { $agent } ({ $agent_kind }), { $folder } klasöründe{ $worktree ->
        [true] , kendi çalışma alanında
       *[other] {""}
    } { $kind } başlatmak istiyor (derinlik { $depth }). İlk istemi:
tui-asks-start-outside = { $node } üzerindeki { $agent } ({ $agent_kind }), kendi klasörünün dışında, { $folder } klasöründe{ $worktree ->
        [true] , kendi çalışma alanında
       *[other] {""}
    } { $kind } başlatmak istiyor (derinlik { $depth }). İlk istemi:
tui-asks-start-remote = Başka bir makinedeki ({ $origin }) { $agent } ({ $agent_kind }), bu makinede ({ $node }) { $folder } klasöründe{ $worktree ->
        [true] , kendi çalışma alanında
       *[other] {""}
    } { $kind } başlatmak istiyor (derinlik { $depth }). İlk istemi:
tui-start-remote-once = Burada verilen yanıt yalnızca bu başlatmaya izin verir. Sormadan daha fazlasını başlatabilmesi için pencereden yanıtlayın.
tui-started-by = { $agent } tarafından başlatıldı
tui-started-by-on = { $machine } üzerinde { $agent } tarafından başlatıldı
tui-blocked = { $agent } sizi bekliyor
tui-machines = Makineler
tui-online = çevrimiçi
tui-offline = çevrimdışı
tui-join-again = yeniden katılmalı (sertifikası sona erdi)
tui-last-seen = son görülme { $unit ->
        [s] { $n } sn
        [min] { $n } dk
        [h] { $n } sa
       *[d] { $n } gün
    } önce
tui-no-agents = Henüz ajan yok. Web’de veya “agora agent start” ile bir ajan başlatın.
tui-state-working = Çalışıyor
tui-state-needs-you = Sizi bekliyor
tui-state-idle = Boşta
tui-state-finished = Bitti
tui-state-failed = Hatayla bitti
# A running agent whose machine is not connected: what it last did is not known now (the window's agent-machine-away).
tui-state-unreachable = Makine uzakta
tui-agent-on = { $machine } üzerinde
tui-agent-on-in = { $machine } üzerinde, { $folder } içinde
tui-agent-changes = { $files } dosya değişti · +{ $plus } −{ $minus }
tui-agent-tokens = { $input } giriş · { $output } çıkış
tui-agent-cost = şimdiye kadar { $amount } { $currency }
# ADR-0123 karar 4: bir ajanın neyle çalıştığı, satırında ("model · çaba") ve ayrıntılarında.
tui-agent-model = { $model }
tui-agent-model-effort = { $model } · { $effort }
tui-agent-model-line = Model: { $model }
tui-agent-model-unknown = Model bilinmiyor
tui-agent-provider = Sağlayıcı: { $provider }
tui-agent-settings = Başlatma ayarları: { $settings }
tui-provider-anthropic = Anthropic
tui-provider-openai = OpenAI
tui-provider-google = Google
tui-provider-mistral = Mistral
tui-provider-xai = xAI
tui-provider-deepseek = DeepSeek
tui-provider-alibaba = Alibaba
tui-provider-moonshot = Moonshot
tui-state-unknown = Bilinmiyor
tui-no-project = (proje yok)
tui-hint-answer = Yukarıdaki ilk isteğe izin vermek için y, reddetmek için n tuşuna basın.
# Ekranda olmayan ya da ekrana az önce gelen bir istek için basılan yanıt tuşu: hiçbir şey gönderilmedi.
tui-look-again = Bir daha bakın, sonra basın.
tui-allowed = İzin verildi.
# ADR-0101: ajanın hatırladığı bir yanıt. Oturum sözleri ADR'nindir; hiçbir tür henüz böyle işaretli değil, "-kept" sözleri gösterilir.
tui-allowed-always = Bu oturum için izin verildi.
tui-allowed-always-kept = Hep izin verildi; ajan bunu hatırlar ve ne kadar tutacağına kendisi karar verir.
tui-allow-always-not-offered = Bu isteğe yalnızca bir kez izin verilebilir.
tui-allow-once-not-offered = Bu ajan bu istek için tek seferlik izin sunmuyor: istek kutusunda A (sekmesinde Alt+A kutuyu açar) oturumunun geri kalanı için izin verir.
tui-allow-once-not-offered-kept = Bu ajan bu istek için tek seferlik izin sunmuyor: istek kutusunda A (sekmesinde Alt+A kutuyu açar) hep izin verir ve ajan bunu hatırlar.
tui-denied = Reddedildi.
tui-not-trusted-at = Bu cihaza o makinede henüz güvenilmiyor. O makinede { $binary } dosyasının klasöründe şunu çalıştırın: { $command }   Ya da başka bir cihazınızdan bunu onaylamasını istemek için { $key-ask } tuşuna basın (parmak izi { $fingerprint }).
tui-not-trusted-at-any = Bu cihaza o makinede henüz güvenilmiyor. O makinede { $binary } dosyasının klasöründe şunu çalıştırın: ./agora node trust { $id } { $key }   (Windows'ta .\agora.exe). Ya da başka bir cihazınızdan bunu onaylamasını istemek için { $key-ask } tuşuna basın (parmak izi { $fingerprint }).
tui-not-trusted = Bu cihaza o makinede henüz güvenilmiyor. O makinede şunu çalıştırın: agora node trust { $id } { $key }   (`agora` orada bulunamazsa komutu agora programının klasöründe çalıştırın: ./agora, Windows'ta .\agora.exe). Ya da başka bir cihazınızdan bunu onaylamasını istemek için { $key-ask } tuşuna basın (parmak izi { $fingerprint }).
tui-device-name = { $host } üzerindeki terminal
tui-device-asked = İstendi. Bu terminali ({ $fingerprint }) makinelerinizin güvendiği başka bir cihazınızda onaylayın: pencerede ya da onun terminal istemcisinde v ile.
tui-devices-none-waiting = Hiçbir cihazınız onayınızı beklemiyor. Bu terminalin parmak izi: { $fingerprint }
tui-device-cannot-vouch = Henüz hiçbir makine bu terminale güvenmiyor; onayı hiçbir yerde geçmez.
tui-device-card =
    { $name } makinelerinizde güvenilir olmak istiyor.
    Parmak izi: { $fingerprint } (o cihazın gösterdiğiyle karşılaştırın)
    Bu terminale güvenilen yerlerde ona da güvenilecek: { $machines }
    Bu terminalin anahtarıyla onaylamak için y'ye, vazgeçmek için başka bir tuşa basın.
tui-device-approved = { $name } onaylandı. Her makine onayınızı kendisi denetler; denetleyince cihaz güvenilir görünür.
tui-approval-not-taken = Yanıtınız alınmadı.
tui-approval-answered-allowed = Bu istek zaten yanıtlandı: izin verildi. Bu yanıt bir şey değiştirmedi.
tui-approval-answered-denied = Bu istek zaten yanıtlandı: reddedildi. Bu yanıt bir şey değiştirmedi.
tui-approval-answered = Bu istek zaten yanıtlandı ya da sona erdi. Bu yanıt bir şey değiştirmedi.
tui-answer-failed = Yanıtınız gönderilemedi ({ $code }).
tui-hint-open = Tab: sonraki ajan · Enter: aç · x: durdur · s: yeni başlat (Ctrl-] geri döner)
tui-opening-failed = Bu terminal açılamadı ({ $code }).
tui-usage = { $input } giriş tokenı · { $output } çıkış tokenı
tui-chat-you = Siz
tui-chat-older-failed = Önceki mesajlar yüklenemedi ({ $reason }). Yeniden denemek için aşağı, sonra tekrar yukarı kaydırın.
tui-chat-agent = { $agent }
tui-chat-tool = çalıştırdı: { $text }
tui-chat-plan = Plan
tui-chat-diff = değiştirdi: { $path }
tui-chat-input = ›
tui-chat-hint = İsteği yazıp Enter’a basın · /mode AD veya /model AD ile geçin · Ctrl-] geri
tui-chat-watching = Yalnız izleyebilirsiniz. İstek, mod ve model için üye rolü gerekir · Ctrl-] geri
tui-chat-mode = mod { $mode }
tui-chat-model = model { $model }
tui-chat-context = bağlam %{ $percent }
tui-notice-turn_failed = (tur başarısız oldu, hata { $rpc_code }; sağlayıcısı isteği reddetmiş olabilir) { $stderr_tail }
tui-notice-turn_stopped = (ajan turunu durdurdu: { $stop_reason })
tui-notice-agent_silent = (bir süre sustu ve hata yazdı) { $stderr_tail }
tui-notice-turn_empty = (tur tek kelime söylenmeden bitti; sağlayıcısı isteği reddetmiş olabilir) { $stderr_tail }
tui-notice-agent_exited = (ajan durdu, adım { $stage }, çıkış kodu { $exit_code }: { $stderr_tail })
tui-notice-agent_refused = (ajan başlamayı reddetti, adım { $stage }, hata { $rpc_code }: { $detail })
tui-notice-no_answer = (ajan bu isteği { $waited_ms } ms içinde aldığını onaylamadı; hâlâ üzerinde çalışıyor olabilir)
tui-notice-prompt_unsure = (bu istem gönderilirken Agora yeniden başladı; ajana ulaştığı kesin değil, bu yüzden yeniden gönderilmedi)
tui-notice-line_too_long = (ajanın bir mesajı Agora'nın okuyamayacağı kadar büyüktü, bu yüzden burada yok; izin istediyse reddedildi)
tui-notice-output_dropped = (Agora yeniden başlarken ajan çalışmaya devam etti; çıktısının { $bytes } baytı kayboldu)
tui-notice-restarting = (ajan beklenmedik şekilde durdu; Agora onu yeniden başlatıyor, deneme { $attempt })
tui-notice-resumed = (devam ettirildi: konuşma burada sürüyor)
tui-notice-started_again = (yeni bir oturum olarak yeniden başladı; önceki konuşma makinede saklanıyor)
tui-notice-inbox_notice = (Agora, ajana diğer ajanlardan gelen mesajların onu beklediğini söyledi)
tui-notice-told_to_carry_on = (Agora, ajana nerede kaldığını kontrol edip devam etmesini söyledi)
tui-notice-gave_up = (ajan { $restarts } yeniden başlatmadan sonra yine beklenmedik şekilde durdu, son çıkış kodu { $exit_code }; Agora onu yeniden başlatmayı bıraktı)
tui-notice-gave_up-no_code = (ajan { $restarts } yeniden başlatmadan sonra yine beklenmedik şekilde durdu; Agora onu yeniden başlatmayı bıraktı)
tui-notice-history_not_saved = (bu konuşma makinesinde kaydedilemedi; ajan çalışmaya devam ediyor, ancak sonraki adımlar yeniden başlatmadan sonra eksik olabilir)
tui-notice-skip_permissions_refused = (ajan sormadan çalışacak şekilde ayarlıydı ve bu makine buna izin vermiyor; Agora onu durdurdu)
tui-notice-other = (ajan bunu bildirdi: { $code })
tui-option-switched = Geçildi.
tui-option-unknown = Ajan { $id } seçeneğini sunmuyor. Sunduğu: { $ids }
tui-option-confirm = { $id } modunda ajan size sormadan çalışır. Yine de geçmek için aynı satırı tekrar yazın.
tui-stopped = Durduruldu.
tui-stop-failed = Durdurulamadı ({ $code }).
tui-stop-confirm = { $agent } durdurulsun mu? Durdurmak için y tuşuna, iptal için başka bir tuşa basın.
tui-forget-confirm = { $agent } listeden kaldırılsın mı? Kaldırmak için y tuşuna, iptal için başka bir tuşa basın.
tui-stop-helpers = Başlattığı { $count } yardımcı hâlâ çalışıyor. Çalışmaya devam etmelerini istiyorsanız 30 saniye içinde küçük harfle n tuşuna basın. Başka bir tuşa basarsanız veya yanıt vermezseniz onlar da durdurulur.
tui-send-failed = Gönderilemedi ({ $code }).
tui-agent-no-answer = Ajan mesajı aldığını doğrulamadı. Bekleyin. Gelişme yoksa yeniden gönderin.
tui-answer-no-answer = Ajan yanıtınızı zamanında almadı. İstek hâlâ açık: biraz bekleyip yeniden yanıtlayın.
tui-agent-exited = Ajan durduğu için mesajı alamadı. Ajanı yeniden başlatın.
tui-start-pick = { $machine } makinesinde hangi ajan başlatılsın? Numarasına basın; başka bir tuşa basarsanız işlem iptal edilir.
tui-start-pick-page = { $machine } makinesinde hangi ajan başlatılsın? Numarasına basın; sonraki sayfa için n'ye basın ({ $page } / { $pages }); başka bir tuşa basarsanız işlem iptal edilir.
tui-start-item = { $n }  { $name }
tui-start-item-last = { $n }  { $name }  (geçen sefer)
tui-start-group-untested = Denenmedi (herkese açık ajan listesinden, henüz Agora'da denenmedi)
tui-start-none = { $machine } makinesinde kurulu bir ajan yok.
tui-start-signed-only = { $name } başlarken programını indirir; bu yüzden makine onu yalnızca bu cihaz başlatmayı imzaladığında başlatır: { $key-folder } tuşuna basın ve klasörünü seçin.
tui-start-missing-item = { $name } (`{ $program }`)
# t-935: changed with the English text; needs a native read.
tui-start-missing = Bu makinede bulunamadı: { $names }. Makine bu programları PATH içinde bulamıyor. Onları oraya kurun ya da o makinedeki Agora'yı bu programların çalıştığı bir terminalden başlatın.
tui-kind-named = { $name } · { $runs }
tui-kind-runs-terminal = terminal
tui-kind-runs-chat = sohbet
tui-start-nowhere = Projesi olan çevrimiçi bir makine yok.
tui-started = { $agent } başlatıldı.
tui-helper-started = Yardımcı başlatıldı: { $agent }.
tui-helper-started-terminal = Yardımcı başlatıldı: { $agent }. Bir terminalde çalıştığı için ilk mesajı ona gönderilmez. Gerekirse kendiniz yazın.
tui-helper-started-brief = Yardımcı başlatıldı: { $agent }. İlk mesajı hazır olduğunda ona gönderilir.
tui-helper-first-typed = Yardımcının ilk mesajı { $agent } ajanının giriş kutusuna yazıldı ama orada doğrulanamadı, bu yüzden gönderilmedi. Hâlâ orada: oradan tamamlayın.
tui-helper-no-kind = Yardımcı için önerilen ajanların hiçbiri { $machine } makinesinde kurulu değil. Oraya birini ekleyin ya da { $key-folder } ile başka bir ajan başlatın.
tui-helper-no-preset = Yardımcı bu sürümle başlatılamıyor.
tui-start-failed = Başlatılamadı ({ $code }).
tui-start-role = Rolünüz burada ajan başlatmanıza izin vermiyor. Gerekirse sahibine sorun.
tui-resume-role = Rolünüz bu ajanı yeniden başlatmanıza izin vermiyor. Sahibine sorun.
tui-cost = yaklaşık { $usd } USD
tui-grant-ask = O makine bu işlemi yapmanıza izin vermeden önce onayınızı istiyor. Bir saatliğine izin vermek için y tuşuna basın; başka bir tuşa basarsanız işlem iptal edilir.
tui-grant-ask-typing = Bu pencerenin { $agent } ajanına bir saat boyunca yazmasına izin verilsin mi? İzin yalnızca buna yeter. İzin vermek için y tuşuna, iptal için başka bir tuşa basın.
tui-grant-ask-prompt = Bu pencerenin { $agent } ajanına bir saat boyunca mesaj göndermesine izin verilsin mi? İzin yalnızca buna yeter. İzin vermek için y tuşuna, iptal için başka bir tuşa basın.
tui-grant-ask-stop = Bu pencerenin { $agent } ajanını bir saat boyunca durdurmasına izin verilsin mi? İzin yalnızca buna yeter. İzin vermek için y tuşuna, iptal için başka bir tuşa basın.
tui-grant-ask-mode = Bu pencerenin { $agent } ajanının modunu bir saat boyunca değiştirmesine izin verilsin mi? İzin yalnızca buna yeter. İzin vermek için y tuşuna, iptal için başka bir tuşa basın.
tui-grant-ask-model = Bu pencerenin { $agent } ajanının modelini bir saat boyunca değiştirmesine izin verilsin mi? İzin yalnızca buna yeter. İzin vermek için y tuşuna, iptal için başka bir tuşa basın.
tui-granted = Bir saatliğine izin verildi.
tui-split-answer = y izin verir, n ilk isteği reddeder
tui-split-answer-read = q geri döner, sonra y izin verir, n reddeder
tui-tab-answer = Alt+Y izin verin, Alt+N reddedin
tui-chat-answer = Alt+Y izin verin, Alt+N reddedin · yazdıklarınız taslakta kalır
tui-tab-answer-always = Alt+Y izin verin, Alt+A bu oturum boyunca hep izin verin (önce sorar), Alt+N reddedin
tui-tab-answer-always-kept = Alt+Y izin verin, Alt+A hep izin verin (önce sorar; ajan hatırlar), Alt+N reddedin
tui-tab-answer-always-only = Alt+A oturumunun geri kalanı için izin verin (önce sorar; tek seferlik izin sunmuyor), Alt+N reddedin
tui-tab-answer-always-only-kept = Alt+A hep izin verin (önce sorar; tek seferlik izin sunmuyor), Alt+N reddedin
tui-chat-answer-always = Alt+Y izin verin, Alt+A bu oturum boyunca hep izin verin (önce sorar), Alt+N reddedin · yazdıklarınız taslakta kalır
tui-chat-answer-always-kept = Alt+Y izin verin, Alt+A hep izin verin (önce sorar; ajan hatırlar), Alt+N reddedin · yazdıklarınız taslakta kalır
tui-chat-answer-always-only = Alt+A oturumunun geri kalanı için izin verin (önce sorar; tek seferlik izin sunmuyor), Alt+N reddedin · yazdıklarınız taslakta kalır
tui-chat-answer-always-only-kept = Alt+A hep izin verin (önce sorar; tek seferlik izin sunmuyor), Alt+N reddedin · yazdıklarınız taslakta kalır
tui-chat-answer-first = Önce isteği cevaplayın (Alt+Y izin verin, Alt+N reddedin); taslağınız duruyor.
tui-view-asked = ! Bir istek sizi bekliyor: cevaplamak için q ile geri dönün
# t-944: needs a native read.
tui-request-choices = Ajan seçim yapmanızı istiyor:
tui-request-allow = İzin verirseniz gönderilecek yanıt: { $item }
tui-request-files = Değiştireceği dosyalar:
tui-request-locations = Ajanın belirttiği diğer konumlar
tui-request-unknown = Ajan ne yapmak istediğini söylemedi.
tui-request-short = İstek kısaltıldı. Bazı ayrıntılar eksik olabilir.
tui-request-more = ve { $count } tane daha
tui-request-item = • { $item }
tui-request-cut = Ajanın isteğinin bir bölümü kısaltıldı. Bu isteğe yalnızca bir kez izin verebilirsiniz.
tui-request-cut-deny = Ajanın isteğinin bir bölümü kısaltıldı.
tui-request-answer = y izin verir · n reddeder · başka bir tuş beklemede bırakır
tui-request-answer-always = y izin verir · A bu oturum boyunca hep izin verir · n reddeder · başka bir tuş beklemede bırakır
tui-request-answer-always-kept = y izin verir · A hep izin verir (ajan hatırlar) · n reddeder · başka bir tuş beklemede bırakır
tui-request-answer-always-only = A oturumunun geri kalanı için izin verir (tek seferlik izin sunmuyor) · n reddeder · başka bir tuş beklemede bırakır
tui-request-answer-always-only-kept = A hep izin verir, ajan hatırlar (tek seferlik izin sunmuyor) · n reddeder · başka bir tuş beklemede bırakır
tui-always-label = Kendi sözleriyle: “{ $label }”
tui-always-warning = Hep izin verirseniz ajan yanıtı oturumu bitene kadar tutar.
tui-always-warning-kept = Hep izin verirseniz neyin kapsandığına ve yanıtı ne kadar tutacağına ajan karar verir; bu, bu oturumdan uzun sürebilir.
tui-always-too-small = Pencere isteğin tamamını ve “hep”in ne demek olduğunu gösteremeyecek kadar küçük, bu yüzden hiçbir şey gönderilmedi. Pencereyi büyütün, sonra yeniden yanıtlayın.
tui-request-review-needed = İsteğin tamamını okumak için izin tuşuna tekrar basın.
tui-request-confirm-once = y Bir kez izin ver
tui-request-confirm-always = A Her zaman izin ver
tui-request-confirm-deny = n Reddet
tui-note-copy = c komutu kopyalar · herhangi bir tuş bunu kapatır
tui-note-close = Herhangi bir tuş bunu kapatır.
tui-copied = Komut panoya kopyalandı.
tui-copied-text = { $count } karakter panoya kopyalandı.
tui-split-asks-start = { $kind } başlatmak istiyor
tui-split-card-more = … { $count } satır daha: tamamını okumak için Enter
tui-split-read-first = İzin vermeden önce isteğin tamamını okuyun: Enter'a basın.
tui-reader-keys = j / k ya da oklar kaydırır · boşluk bir sayfa iner · q geri döner
tui-reader-keys-short = q Geri · ↑↓ Kaydır
tui-split-pick = Soldan bir ajan seçin
tui-split-no-screen = Terminali açılıyor…
tui-split-status = { $online }/{ $total } makine · { $agents } ajan · { $waiting } sizi bekliyor
tui-split-keys = ↑↓ seç · Enter aç · s başlat · f klasör · x durdur · u devam et · d kaldır · a onay iste · v cihazlar · q çık
tui-split-keys-viewer = ↑↓ seç · Enter aç · a onay iste · q çık
tui-split-chat = Terminali yok: Enter konuşmasını açar
tui-folder-title = { $machine } üzerinde bir klasörde ajan başlat
tui-folder-keys = ↑↓ seç · Enter aç · ⌫ yukarı · Boşluk burada başlat · m makine · Esc vazgeç
tui-folder-keys-short = ↑↓ seç  Enter aç  ⌫ üst  Boşluk başlat  m makine  Esc çık
tui-folder-projects = Bu makinedeki projeleriniz
tui-folder-projects-keys = ↑↓ seç · Enter aç · m makine · Esc vazgeç
tui-folder-git = git
tui-folder-empty = Burada klasör yok.
tui-folder-more = … gösterilenden fazla klasör var (ilk { $n })
tui-folder-unsupported = Bu makine klasörlerini henüz listeleyemiyor (güncelleyin).
tui-clock-off = O makine isteğin süresinin dolduğunu söyledi. Yeniden deneyin; yine olursa bu cihazın ve o makinenin saatini kontrol edin.
tui-folder-failed = O klasör açılamadı ({ $code }).
tui-folder-role = Rolünüz bu klasörü seçmenize izin vermiyor. Sahibine sorun.
tui-viewer-watching = Burada izleyebilirsiniz. Başlatmak, durdurmak ve istekleri cevaplamak için üye rolü gerekir. Sahibine sorun.
tui-folder-identity = Bu klasörün projesi son ajandan beri değişti. Yine de başlatmak için y, vazgeçmek için başka bir tuş.
tui-forgot = Listeden kaldırıldı.
tui-forget-running = Hâlâ çalışıyor: önce durdurun ({ $key-stop }).
tui-forget-failed = Kaldırılamadı: { $reason }
tui-forget-action = ajanı kaldırma
tui-interrupted = makinesiyle birlikte durdu
tui-tree-resume = durdu { $key-resume }/{ $key-again }
tui-tree-again = durdu { $key-again }
tui-paused = duraklatıldı
tui-paused-resume = duraklatıldı · { $key-resume } devam et · { $key-again } yeniden başlat
tui-paused-again = duraklatıldı · { $key-again } yeniden başlat
tui-tree-paused = duraklatıldı { $key-resume }/{ $key-again }
tui-tree-paused-again = duraklatıldı { $key-again }
tui-interrupted-resume = makinesiyle birlikte durdu · { $key-resume } devam et · { $key-again } yeniden başlat
tui-interrupted-again = makinesiyle birlikte durdu · { $key-again } yeniden başlat
tui-resumed = { $agent } yeniden çalışıyor.
tui-resume-not-interrupted = Yalnızca duraklatılmış ya da makinesiyle birlikte durmuş bir ajan devam ettirilebilir ({ $key-resume }) ya da yeniden başlatılabilir ({ $key-again }).
tui-resume-failed = Başlamadı: { $reason }
tui-resume-cannot = Kendi konuşmasını sürdüremiyor. { $key-again } onu klasöründe yeniden başlatır (yeni bir konuşma).
tui-resume-confirm = { $agent } ajanını devam ettirmek için 5 saniye içinde yeniden { $key-resume } tuşuna basın.
tui-again-confirm = { $agent } ajanını klasöründe yeniden başlatmak için 5 saniye içinde yeniden { $key-again } tuşuna basın (yeni bir konuşma).
tui-interrupted-running = makinesi yeniden başlamadan önceki haliyle hâlâ çalışıyor · { $key-stop } durdurur
tui-resume-still-running = Yeniden başlamadan önceki işlemi hâlâ çalışıyor. Önce { $key-stop } ile durdurun, sonra devam ettirin.

# ADR-0059: launch options (manifest `[[launch.option]]` labels)
option-skip-permissions = Sormadan
setting-provider = Sağlayıcı
setting-model = Model
setting-effort = Efor
tui-start-setting = { $name }: { $value }
tui-start-how-it-acts = Nasıl çalışsın
tui-start-does-not-ask = İzin verirseniz bu yardımcı, çalıştığı sürece size sormadan komut çalıştırır ve dosyaları değiştirir.
tui-start-approval-confirm-skip = Yardımcı sormadan çalışsın mı? "{ $name }" seçiliyken çalıştığı sürece komut çalıştırır ve dosyaları size sormadan değiştirir. Sormadan başlatmak için s'ye basın; y dahil başka her tuş sormaya devam ettirir.
option-ask = Önce sorsun
tui-start-acts = Nasıl çalışsın? Numarasına basın; Enter ya da başka bir tuş önce sordurur.
tui-start-confirm-skip = Ajan sormadan çalışsın mı? "{ $name }" seçiliyken çalıştığı sürece komut çalıştırır ve dosyaları size sormadan değiştirir. Sormadan başlatmak için y'ye basın; başka bir tuş sormaya devam ettirir.
tui-badge-no-ask = sormuyor
tui-badge-no-ask-session = bu oturumda sormuyor
tui-badge-no-ask-session-detail = Size önce sormadan çalışır; sona erene veya geri alınana kadar sürer
# ADR-0155 (t-11227): an agent's team role after its name; the leader's star is part of its words, never a colour alone.
tui-role-leader = ★ Lider
tui-role-developer = Geliştirici
tui-role-reviewer = İnceleyen
tui-role-communications = İletişim
tui-role-board-keeper = Görev listesi sorumlusu
tui-badge-asks-less = daha az sorar
# ADR-0154: which conversation a start in a folder begins with. Needs a native read.
tui-session-question = Hangi konuşmayla başlasın? Numarasına basın; Enter yeni bir konuşma başlatır.
tui-session-new = Yeni konuşma
tui-session-untitled = Başlıksız konuşma
tui-session-open = Agora'da { $agent } olarak açık
tui-session-interrupted = yeniden başlatmayla durdu, { $agent } tutuyor
tui-session-recent = az önce yazıldı, başka bir terminalde açık olabilir
tui-session-failed = Önceki konuşmalar listelenemedi ({ $code }). Yeni bir konuşma yine başlatılabilir.
tui-session-page = Sayfa { $page } / { $pages }. Sonraki için n'ye basın.
tui-session-held = O konuşma Agora'da { $agent } olarak açık. Bunun yerine o ajana gidin; hiçbir şey başlatılmadı.
tui-session-held-interrupted = O konuşma, bir yeniden başlatmanın durdurduğu { $agent } ajanına ait. Bunun yerine o ajanı sürdürün; hiçbir şey başlatılmadı.
tui-session-not-found = Bu konuşma açılamadı. İlk kullanıldığı klasörü ve hesabı kontrol edin, sonra yeniden seçin.
tui-session-in-use = Bu makinedeki bir ajan o konuşmayı zaten açık tutuyor. Hiçbir şey başlatılmadı.
# ADR-0094: a person runs an agent by hand in this Shell.
tui-runs-inside = Shell içinde { $name }

## A chat agent's tool call in words (as the web window says it)
tui-tool-read = Okuma
tui-tool-edit = Düzenleme
tui-tool-run = Komut
tui-tool-search = Arama
tui-tool-fetch = Web sayfası
tui-tool-delete = Silme
tui-tool-move = Taşıma
tui-tool-think = Düşünme
tui-tool-other = Adım
# ADR-0161: what a working agent without a task is doing now, from its machine's words (path, tool and step are the agent's own).
tui-activity-read = { $path } okunuyor
tui-activity-read-none = Dosyalar okunuyor
tui-activity-edit = { $path } düzenleniyor
tui-activity-edit-none = Dosyalar düzenleniyor
tui-activity-delete = { $path } siliniyor
tui-activity-delete-none = Dosyalar siliniyor
tui-activity-move = { $path } taşınıyor
tui-activity-move-none = Dosyalar taşınıyor
tui-activity-search = { $path } içinde aranıyor
tui-activity-search-none = Aranıyor
tui-activity-run = { $path } içinde komut çalışıyor
tui-activity-run-none = Komut çalışıyor
tui-activity-think = Düşünüyor
tui-activity-think-none = Düşünüyor
tui-activity-fetch = { $path } getiriliyor
tui-activity-fetch-none = Sayfa getiriliyor
tui-activity-other = { $path } üzerinde çalışıyor
tui-activity-other-none = Bir araç kullanıyor
tui-activity-tool = { $tool } kullanıyor
tui-activity-step = { $step }

## The app shell (ADR-0063 stage 2)
tui-app-keys-tree = { $key-commands } komutlar · Enter aç · { $key-quit } çık · { $key-next } sizi bekleyen sıradaki ajan · y / n cevapla · { $key-start } başlat · { $key-folder } klasör · { $key-stop } durdur · { $key-resume } devam · { $key-changes } değişiklikler · { $key-files } dosyalar · { $key-board } görevler · { $key-remove } kaldır · { $key-ask } onay iste · { $key-devices } cihazlar · Tab sonraki bölüm · { $key-details } ayrıntılar
tui-app-keys-tree-calm = { $key-commands } komutlar · Enter aç · { $key-quit } çık · { $key-next } sizi bekleyen sıradaki ajan · { $key-start } başlat · { $key-folder } klasör · { $key-stop } durdur · { $key-resume } devam · { $key-changes } değişiklikler · { $key-files } dosyalar · { $key-board } görevler · { $key-remove } kaldır · { $key-ask } onay iste · { $key-devices } cihazlar · Tab sonraki bölüm · { $key-details } ayrıntılar
tui-app-keys-tree-viewer = { $key-commands } komutlar · Enter aç · { $key-quit } çık · { $key-next } sizi bekleyen sıradaki ajan · { $key-changes } değişiklikler · { $key-files } dosyalar · { $key-board } görevler · { $key-ask } onay iste · Tab sonraki bölüm · { $key-details } ayrıntılar
tui-app-keys-terminal = Ctrl-] ya da F12 listeye dön · Tuşlarınız ajana gider · { $key-commands-tab } komutlar · { $key-tabs } sekmeler · { $key-mouse-tab } fare
tui-app-keys-terminal-viewer = Ctrl-] ya da F12 listeye dön · İzliyorsunuz: tuşlarınız gitmez · { $key-commands-tab } komutlar · { $key-tabs } sekmeler · { $key-mouse-tab } fare
tui-app-keys-terminal-waiting = Sizi bekliyor: Alt+Y izin verin · Alt+N reddedin · Ctrl-] ya da F12 listeye dön · { $key-commands-tab } komutlar
tui-app-keys-inspector = Tab sonraki bölüm · Esc listeye dön · { $key-commands } komutlar
tui-app-keys-palette = Süzmek için yazın · ↑↓ seç · Enter çalıştır · Esc kapat
tui-app-mouse-on = fare açık (metin seçmek için { $key-mouse } ile bırakın)
tui-app-mouse-off = fare kapalı ({ $key-mouse } ile geri alın)
tui-app-no-agent = Soldan bir ajan seçip Enter'a basın; terminali burada görünür.
tui-app-welcome-title = Kaldığınız yerden devam edin
tui-app-welcome-start = Ajan başlat
tui-app-welcome-running = Şu an çalışanlar
tui-app-welcome-none = Henüz çalışan bir ajan yok.
tui-app-welcome-search = Arama ve komutlar
tui-app-welcome-next = Sizi bekleyen sıradaki ajana geçin
tui-app-tabs-waiting = { $count } bekliyor · Ctrl-] { $key-next }
tui-app-scrolled = ↑ { $count } satır geride · aşağı dönmek için yazın
tui-app-self-terminal = Bu sekme bu istemcinin çalıştığı terminal; boyutuna dokunulmuyor (her seferinde bu pencereyi küçültürdü).
tui-app-no-screen = Bu ajanın terminali açılıyor.
tui-app-no-screen-unreachable = Agora'nıza henüz ulaşılamıyor, bu yüzden bu ajanın terminali açılamıyor. İstemci denemeyi sürdürüyor.
tui-app-tree-empty = Henüz ajan yok.
tui-app-palette-title = Komutlar
tui-app-palette-none = Eşleşen yok.
tui-app-cmd-open = { $name } aç
tui-app-cmd-next = Sizi bekleyen sonraki ajana gidin
tui-app-cmd-allow = Bekleyen isteğe izin ver (y)
tui-app-cmd-allow-always = Bekleyen isteğe bu oturum boyunca hep izin ver… (önce sorar)
tui-app-cmd-allow-always-kept = Bekleyen isteğe hep izin ver… (önce sorar; ajan hatırlar)
tui-app-cmd-deny = Bekleyen isteği reddet (n)
tui-app-cmd-start = Ajan başlat ({ $key-start })
tui-app-cmd-folder = Bir klasörde ajan başlat ({ $key-folder })
tui-app-cmd-helper = Bir klasörde Yardımcı başlat
tui-app-cmd-stop = Seçili ajanı durdur ({ $key-stop })
tui-app-cmd-resume = Seçili ajana devam et ({ $key-resume })
tui-app-cmd-again = Seçili ajanı yeniden başlat ({ $key-again })
tui-app-cmd-remove = Seçili ajanı kaldır ({ $key-remove })
tui-app-cmd-review = Seçili ajanın değiştirdiklerini gör ({ $key-changes })
tui-app-cmd-files = Seçili ajanın dosyalarına göz at ({ $key-files })
tui-files-empty = Bu klasör boş.
tui-files-keys = ↑↓ seç · Enter aç · ⌫ yukarı · q ya da Esc geri
tui-files-file-keys = ↑↓ kaydır · Boşluk / b bir sayfa · g / G baş / son · ⌫, q ya da Esc klasöre dön
tui-files-binary = İkili bir dosya ({ $size }): gösterilmiyor.
tui-files-failed = Okunamadı ({ $code }).
tui-files-private = gizli
tui-files-secret = Gizli tutuluyor: bir sır içeriyor olabilir
tui-review-files = { $count } dosya değişti
tui-review-none = Henüz bir şey değişmedi.
tui-review-hidden = Değişti, içerik gizli (+{ $added } -{ $removed }). Gizli tutuluyor: bir sır içeriyor olabilir
tui-review-unread = { $total } değişen dosyadan { $count } tanesinin burada satırı yok: tek seferde okunamayacak kadar çok değişiklik vardı.
tui-review-status-added = eklendi
tui-review-status-modified = değişti
tui-review-status-deleted = silindi
tui-review-status-renamed = yeniden adlandırıldı
tui-review-keys = ↑↓ kaydır · Boşluk / b bir sayfa · g / G baş / son · q ya da Esc geri
tui-review-keys-unread = ↑↓ kaydır · n / p gösterilmeyen bir dosya seç · Enter yalnız onu oku · q ya da Esc geri
tui-review-read-failed = Bu dosya tek başına okunamadı ({ $code }).
tui-review-read-unnamed = Bu dosyanın adı makineye gönderilemiyor; web penceresinde açın.
# t-935: changed with the English text; needs a native read.
tui-review-nowhere = Bu ajanın değişikliklerini gösterecek bir klasörü ya da çalışma alanı yok.
tui-review-failed = Değişiklikleri okunamadı ({ $code }).
tui-app-cmd-ask = Bu terminalin onayını diğer cihazlarınızdan isteyin ({ $key-ask })
tui-app-cmd-devices = Bekleyen bir cihazı onayla ({ $key-devices })
tui-app-cmd-grant = Makine reddettiyse 1 saat yazmaya izin ver ({ $key-grant })
tui-app-cmd-mouse = Fareyi aç ya da kapat
tui-app-cmd-inspector = Ayrıntıları göster ya da gizle
tui-app-cmd-close = Bu sekmeyi kapat
tui-tab-closed-view = Sekme kapandı.
tui-tab-closed = Sekme kapandı. { $agent } çalışmaya devam ediyor; { $key-stop } ile durdurulur.
tui-app-cmd-quit = Çık
tui-app-old-machines = { $count } eski makine (bir gündür görülmedi)
tui-app-cmd-cleanup = Eski makineleri temizle
tui-cleanup-none = Eski makine yok: her makine son bir gün içinde görüldü.
tui-cleanup-title = { $count } eski makine temizlensin mi?
tui-cleanup-explain = Unutulan makineler ve bitmiş ajanları bütün pencerelerden çıkar. Yaptıkları geçmişte ve maliyetlerde kalır. Yeniden bağlanan bir makine geri gelir.
tui-cleanup-keys = y unutur · r unutur ve yeniden bağlanırlarsa reddeder · başka bir tuş tutar
tui-cleanup-done = { $count } makine unutuldu.
tui-cleanup-failed = Bir makine unutulamadı ({ $code }); öncesinde { $count } unutuldu.
tui-cleanup-role = Eski makineleri yalnızca sahip temizleyebilir. Hiçbir şey gönderilmedi.
tui-app-start-read = Tamamını okudunuz. y izin verir, n reddeder.
tui-app-start-read-first = Tamamını okumak için y tuşuna basın.
tui-tab-answer-start = Alt+Y oku veya izin ver · Alt+N reddet · Ctrl-] ya da F12 listeye dön · { $key-commands-tab } komutlar
tui-tab-answer-deny = Alt+N reddet · Ctrl-] ya da F12 listeye dön · { $key-commands-tab } komutlar
tui-tab-answer-back = Ctrl-] ya da F12 listeye dön · { $key-commands-tab } komutlar
tui-tab-answer-read-first = Tamamını okumak için Alt+Y tuşlarına basın.
tui-tab-answer-reader = q geri döner, sonra Alt+Y izin verir, Alt+N reddeder
tui-app-card-more = … { $count } satır daha

# ADR-0088: bir makine dinleyen bir sunucu gördü. Terminal sayfayı gösteremez; pencerenin Önizleme bölümü açar.
tui-preview-suggested = { $agent }, uygulamasının { $port } portunda olduğunu söylüyor ({ $machine }). Pencerede Önizleme'den açın.
tui-preview-suggested-started = { $agent }, { $port } portunda bir sunucu başlattı ({ $machine }). Pencerede Önizleme'den açın.
tui-app-cmd-open-offered = Bir ajanın açmak istediği adresi aç
tui-open-url-offered = { $agent }, { $address } adresini açmak istiyor. { $key-open-url } burada açar.
tui-open-url-offered-loopback = { $agent }, kendi makinesinde { $address } adresini açmak istiyor. Pencerede Önizleme'den açın.
tui-open-url-offered-elsewhere = { $agent }, { $address } adresini açmak istiyor. Pencereden açın: bu terminal başka bir bilgisayarda çalışıyor.
tui-open-url-elsewhere = { $address } adresini pencereden açın: bu terminal başka bir bilgisayarda çalışıyor.
tui-open-url-opened = { $address } açıldı
tui-open-url-not-opened = { $address } bu bilgisayarda açılamadı.
tui-open-url-gone = { $address } artık sunulmuyor. Ajandan yeniden açmasını isteyin.
tui-open-url-failed = { $address } açılamadı ({ $code }).
tui-open-url-none = Adres açmak isteyen bir ajan yok.
tui-preview-suggested-machine = { $machine } üzerinde { $port } portu bildirildi. Pencerede Önizleme'den açın.

# ADR-0065: the owner's card for a machine that asks to join (the same words as the web's pair-*).
tui-pair-machine-title = Yeni bir makine katılmak istiyor
tui-pair-browser-title = Bir tarayıcı oturum açmak istiyor
tui-pair-name = Ad
tui-pair-system = Sistem
tui-pair-address = Adres
tui-pair-number = Numara
tui-pair-machine-compare = Yeni makinedeki numarayla karşılaştırın. Yalnızca aynıysa onaylayın.
tui-pair-browser-compare = O tarayıcıdaki numarayla karşılaştırın. Yalnızca aynıysa onaylayın.
tui-pair-expires = { $time } içinde sona erer
tui-pair-ran-out = Bu isteğin süresi doldu. Yeni makine yeniden isteyebilir.
tui-pair-offline = Şu anda bağlı değil. Bağlantı geri gelince yanıtlayabilirsiniz.
tui-pair-replace-off = Var olan makinenin yerine geç: hayır. "{ $name }" adlı bir makine zaten katılmış.
tui-pair-replace-on = Var olan makinenin yerine geç: evet. "{ $name }" zaten katılmış, eskisi erişimini kaybeder.
tui-pair-confirm = İki numara tamamen aynı mı?
tui-pair-keys = a onaylar, d reddeder, Esc sonraya bırakır
tui-pair-keys-taken = a onaylar, r yerine geçmeyi değiştirir, d reddeder, Esc sonraya bırakır
tui-pair-keys-confirm = y: evet, aynı. Başka bir tuş geri döner.
tui-pair-asked = ! Bir makine katılmak istiyor: okumak için { $key-pair } tuşuna basın
tui-pair-asked-more = ! { $count } makine katılmak istiyor: ilkini okumak için { $key-pair } tuşuna basın
tui-pair-none = Katılmak isteyen bir makine yok.
tui-pair-answer-sent = Yanıt gönderildi.
tui-pair-denied = Reddedildi. O makineye hiçbir şey verilmedi.
tui-pair-gone = Bu istek zaten sona ermiş.
tui-pair-failed = Yanıt gönderilemedi ({ $code }).
tui-pair-result-approved = { $name } onaylandı, katılıyor.
tui-pair-result-denied = { $name } reddedildi.
tui-pair-result-expired = { $name } isteğinin süresi doldu.
tui-pair-result-closed = { $name } isteği iptal edildi.
tui-app-cmd-pair = Bir makinenin katılma isteğini oku ({ $key-pair })
tui-link-confirm = Bağlantı: { $url } (açmak için Ctrl+tıklamayı tekrarlayın)
tui-link-opened = { $url } açıldı
tui-link-failed = { $url } açılamadı. Bunun yerine terminalden kopyalayın.
tui-typing-needs-ok = Ctrl-] ardından { $key-grant }: { $agent } için bir saatliğine yazmaya izin verin. Önce onayınız gerekiyor.
tui-typing-lost = Son yazdıklarınız bu makineye ulaşmamış olabilir. Yeniden yazmadan önce ekrana bakın.
# Aynısı, alt satır dar olduğunda: en çok 53 sütun.
tui-typing-lost-short = Yazdığınız ulaşmamış olabilir. Önce ekrana bakın.
# ADR-0095: terminal istemcisinde proje görevleri ve "Bir ajana ver".
tui-app-cmd-board = Seçili ajanın proje görevlerini aç ({ $key-board })
tui-board-no-project = Seçili ajanın projesi olmadığı için görev listesi gösterilemiyor.
tui-board-title = Proje: { $project }
tui-board-project-machine = { $project } · { $machine }
tui-board-empty = Henüz görev yok. Ajanların bu proje için eklediği görevler burada görünür.
tui-board-col-backlog = Bekleyen ({ $count })
tui-board-col-doing = Yapılıyor ({ $count })
tui-board-col-done = Bitti ({ $count })
tui-board-col-backlog-empty = Bekleyen görev yok.
tui-board-col-doing-empty = Devam eden görev yok.
tui-board-col-done-empty = Henüz biten görev yok.
# t-945: needs a native read.
tui-board-owner-elsewhere = Başka bir makinedeki bir ajan
tui-board-untitled = Adsız görev
tui-board-more = ve { $count } tane daha
tui-board-group-column = Aşama
tui-board-group-agent = Ajan
tui-board-group-machine = Makine
tui-board-filter-all = Tümü
tui-board-no-agent = Atanmamış
tui-board-no-machine = Henüz makine yok
tui-board-unseen-agent = Göremediğiniz bir ajan
tui-board-unseen-machine = Göremediğiniz bir makine
tui-board-no-matches = Süzgeçlerle eşleşen görev yok.
tui-board-status-backlog = Bekleyen
tui-board-status-doing = Yapılıyor
tui-board-status-review = İnceleme
tui-board-status-done = Bitti
tui-board-card-held = { $count } dosya tutuluyor
tui-board-flow = Akış · { $name } · { $state }
tui-board-flow-many = Akışlar ({ $count }) · { $flows }
tui-board-flow-interrupted = Akış · { $state } · { $name }
tui-board-flow-still = İlerlemiyor
tui-board-flow-refusing = İmzalayan cihaza güvenmeyen makineler: { $machines }
tui-board-flow-running = Çalışıyor
tui-board-flow-budget-spent = Bütçe bitti
tui-board-flow-stopped = Durduruldu
tui-board-flow-expired = Süresi doldu
tui-board-flow-tasks = en çok { $limit } görev
tui-board-flow-tasks-of = { $limit } görevden { $used }
tui-board-flow-checks = saatte en çok { $limit } denetim
tui-board-flow-checks-of = bu saat { $limit } denetimden { $used }
tui-board-flow-stop-keys = x akış çalışmasını durdur · X akışı durdur
tui-board-flow-stop-keys-many = x kartın akışını durdur · X durdurulacak akışı seç
tui-board-flow-stop-pick-title = Durdurulacak akışı seçin
tui-board-flow-stop-pick-keys = ↑↓ seç · Enter bu akışı seç · Esc geri
tui-board-flow-stop-run-title = "{ $title }" görevinin akış çalışması durdurulsun mu?
tui-board-flow-stop-run-body = { $name } bu görevi siz Sıradaki’ye taşıyana kadar atlar. Verilmiş iş ajanda kalır. Diğer görevler sürer.
tui-board-flow-stop-all-title = { $name } akışı durdurulsun mu?
tui-board-flow-stop-all-body = Siz yeniden başlatana kadar bu akış görev almaz ve ilerletmez. Verilmiş işler ajanında kalır.
tui-board-flow-stop-confirm-keys = Durdurmak için y, vazgeçmek için başka bir tuş.
tui-board-flow-stopped-run = Bu görevin akış çalışması durduruldu.
tui-board-flow-stopped-all = Akış durduruldu.
tui-flow-stop-refused = Akış durdurulmadı. Görev sınırına ulaştığı için hâlâ duraklatılmışsa görev listesini tutan makinede Agora’yı güncelleyip yeniden deneyin.
tui-flow-ended = Bu akış artık çalışmıyor.
tui-flow-stop-forbidden = Akışı durdurma yetkiniz yok. Agora sahibinden akışı durdurmasını isteyin.
tui-flow-task-ended = Akış artık bu görevde çalışmıyor.
tui-board-flow-no-run = Bu görevin durdurulacak bir akış çalışması yok.
tui-board-flow-none = Çalışan akış yok.
tui-board-controls = G grupla: { $group } · a ajan: { $agent } · M makine: { $machine }
# t-10886: the board's find line (`/`): words that each match a task's number, title, labels, parent's title, agent or machine.
tui-board-find = / süz
tui-board-find-text = / süz: { $text }
tui-board-find-keys = Görev no, başlık, etiket, ajan veya makine yazın · Enter koru · Esc temizle
tui-board-lane = { $name } ({ $count })
tui-board-keys = ↑↓ seç·q geri·Enter/g ver·m sun·r rapor·c konuşma·f dosyalar·h geçmiş·S ayarlar
tui-board-keys-viewer = ↑↓ seç · q veya Esc geri · c konuşma · f dosyalar · h geçmiş
tui-board-local-keys = ↑↓ seç · q geri · r rapor · c konuşma · f dosyalar · h geçmiş
tui-board-local-give-keys = ↑↓ seç · q geri · Enter/g ver · r rapor · c konuşma · f dosyalar · h geçmiş
tui-board-partial = Görevlerin yalnızca bir bölümü gösteriliyor.
tui-board-local-give-unavailable = Bu görevleri saklayan makine henüz bir ajana görev veremiyor.
tui-board-frozen = Görevler ortak görev listesine taşınırken bu liste yalnızca okunabilir.
tui-board-backlog-only = Yalnızca Bekleyen sütunundaki bir görev bir ajana verilebilir.
tui-machine-name-id = { $name } · { $id }
tui-give-title = Bir ajana ver
tui-give-pick-hint = { $project } projesinde çalışan ajanlar. Yardımcılar, onları başlatan ajanın altında listelenir.
tui-give-none = { $project } projesinde, görev alabilen bağlı bir makinede çalışan ajan yok. Önce bir ajan başlatın.
tui-give-pick-keys = ↑↓ seç · Enter bu ajanı seç · Esc geri
tui-give-none-keys = Esc geri
tui-give-row-detail = { $machine } üzerinde { $kind }
tui-give-row-helper = Yardımcı · { $machine } üzerinde { $kind }
tui-give-confirm-title = Bu görev { $agent } ajanına verilsin mi?
tui-give-field-task = Görev: { $value }
tui-give-field-agent = Ajan: { $value }
tui-give-field-kind = Tür: { $value }
tui-give-field-machine = Makine: { $value }
tui-give-field-project = Proje: { $value }
tui-give-confirm-no-ask = { $agent } onay istemeden çalışır: bu görevde dosyaları değiştirmeden veya komut çalıştırmadan önce size sormaz.
tui-give-confirm-body = Ajan görevi bir mesaj olarak alır. Ajan meşgulken ya da terminalinde yarım yazı varken görev bekler. Ajan kendi ayarlarını korur ve onayınızı gerektiren her şey yine size sorulur.
tui-give-confirm-keys = Görevi vermek için g, geri dönmek için n veya Esc tuşuna basın.
tui-give-sent = { $agent } ajanına gönderildi.
tui-give-queued = { $agent } ajanına gönderildi. Meşgulken ya da yarım yazısı varken bekler.
tui-give-failed = Görev gönderilemedi ({ $code }). Yeniden deneyin.
tui-give-refused-paste = Bu ajanın terminal programı yapıştırılan bir görevi alamıyor. Başka bir ajan seçin ya da görevi ona kendiniz yazın.
tui-give-refused-waiting = Bu ajanı bekleyen bir görev zaten var. Ajan onu alana kadar bekleyin ya da başka bir ajan seçin.
tui-give-refused-limited = Son bir dakikada ajanlara { $limit } görev vermeyi denediniz. Biraz bekleyip yeniden deneyin.
tui-give-refused-grant = Bu makine hâlâ önce izninizi istiyor. Hiçbir şey gönderilmedi.
tui-give-refused-offline = O makine şu anda bağlı değil.
tui-give-refused-local-board = Görev verilmedi. Görev listesini yeniden açın. Hâlâ ulaşılamıyorsa listeyi saklayan makineyi kontrol edin.
tui-give-refused-forbidden = Bu ajana görev verme izniniz yok.
tui-give-refused-other-project = O ajan bu görevin projesine ait değil.
tui-give-target-gone = O ajan durdu, kapatıldı ya da bu projeden ayrıldı. Hiçbir şey gönderilmedi; başka bir ajan seçin.
tui-give-machine-unsupported = O ajanın makinesi henüz görev alamıyor; güncellenmesi gerekebilir. Hiçbir şey gönderilmedi.
tui-give-grant-declined = Makinenin izni verilmedi, bu yüzden hiçbir şey gönderilmedi. Yeniden deneyebilirsiniz.
tui-grant-ask-give = Bu pencerenin bir saat boyunca { $agent } ajanına listeden görev vermesine izin verilsin mi? İzin yalnızca bu işlem için geçerlidir. İzin vermek için y tuşuna, iptal için başka bir tuşa basın.
tui-give-too-small = Bu terminal onayın tamamını gösteremeyecek kadar küçük, bu yüzden görev buradan verilemez. Pencereyi büyütün ya da geri dönmek için n veya Esc tuşuna basın.

# ADR-0113 adım 3: terminal istemcisinde temalar. Sorunlar web penceresinin sözcükleriyle (web.ftl theme-error-*).
tui-app-cmd-theme = Tema… ({ $key-theme })
tui-app-cmd-last-reply = Son yanıtı kopyala… ({ $key-last-reply })
tui-app-cmd-read-files = Gösterilen değişiklikleri ve dosyaları yenile ({ $key-read-files })
tui-theme-title = Tema
tui-theme-folder = Tema dosyaları { $folder } klasörüne konur. Kullanılan tema dosyası değiştiğinde yeniden okunur.
tui-theme-keys = ↑↓ seç · Enter bu temayı kullan · q veya Esc geri
tui-theme-terminal = Terminalinizin renkleri
tui-theme-terminal-hint = Tema yok: pencere terminalinizin gösterdiği renklerle çizilir.
tui-theme-name-dark = Koyu
tui-theme-name-light = Açık
tui-theme-name-high-contrast = Yüksek karşıtlık
tui-theme-name-large-text = Büyük yazı
tui-theme-name-slate = Arduvaz
tui-theme-name-sand = Kum
tui-theme-scheme-dark = koyu
tui-theme-scheme-light = açık
tui-theme-with-scheme = { $name } · { $scheme }
tui-theme-refused-row = { $file } · kullanılamıyor
tui-theme-in-file = Dosya: { $file }
tui-theme-starter = Bir başlangıç teması. Palet: { $project } ({ $licence } lisansı).
tui-theme-shows = { $scheme } renkleriyle gösterilir.
tui-theme-unused = Terminal istemcisinde kullanılmayanlar: { $list }.
tui-theme-unused-sizes = yazı boyutu, boşluk ve köşeler
tui-theme-unused-text = yazı tipleri ve yazı biçimi
tui-theme-unused-region = { $region } renkleri
tui-theme-unused-cursor = imleç rengi
tui-theme-unused-syntax = kod renkleri
tui-theme-unused-card = ajan kartlarının görünümü
tui-theme-chrome-tab-bar = sekme çubuğunun yeri
tui-theme-chrome-tab-style = sekme biçimi
tui-theme-chrome-state-display = ajan durumunun gösterimi
tui-theme-chrome-icons = simgeler
tui-theme-chrome-shadow = gölgeler
tui-theme-chrome-motion = hareket
tui-theme-chrome-glow = üstteki ışıltı
tui-theme-warnings = Gösteriliyor, ama bazı renkler yer yer zor görünür:
tui-theme-refused = Bu dosya kullanılamıyor:
tui-theme-cannot-use = Bu dosya kullanılamıyor; nedenleri aşağıda.
tui-theme-no-colour = Bu terminalde renkler kapalı (NO_COLOR), bu yüzden tema gösterilmez. Seçim, renkli bir terminal için saklanır.
tui-theme-chosen = Tema: { $name }.
tui-theme-not-kept = Tema: { $name }, şimdilik: bir sonraki açılış için saklanamadı ({ $code }).
tui-theme-fell-back = { $file } tema dosyası şu an kullanılamıyor, bu yüzden terminalinizin renkleri gösteriliyor. Nedenini görmek için { $key-theme } tuşuna basın.
tui-theme-in-pack = "{ $pack }" paketinde ({ $file } dosyası): { $count } temadan { $n }. tema.
tui-theme-pack-unused = Pakette ayrıca, terminal istemcisinde kullanılmayanlar: { $list }.
tui-theme-pack-layouts = { $count ->
    [one] 1 kayıtlı yerleşim
   *[other] { $count } kayıtlı yerleşim
}
tui-theme-pack-keys = { $count ->
    [one] 1 komutun tuşları
   *[other] { $count } komutun tuşları
}
tui-theme-error-pack-field = "{ $field }" bir tema paketinin parçası değil.
tui-theme-error-pack-name = Tema paketinin 1 ile { $max } karakter arasında, ";", "<" ya da "url(" içermeyen bir adı olmalı.
tui-theme-error-pack-part = "{ $part }", tema paketinin onu tuttuğu biçimde değil.
tui-theme-error-pack-too-many-themes = Bir tema paketinde en çok { $max } tema olabilir.
tui-theme-error-pack-too-many-layouts = Bir tema paketinde en çok { $max } yerleşim olabilir.
tui-theme-error-pack-theme-format = Paketin { $n }. teması güncel biçimde bir tema değil.
tui-theme-error-in-pack-theme = Paketin { $n }. teması: { $text }
tui-theme-error-pack-no-themes = Bu tema paketinde tema yok. İçindeki { $layouts ->
    [one] 1 yerleşim
   *[other] { $layouts } yerleşim
} ve { $keys ->
    [one] 1 komutun
   *[other] { $keys } komutun
} tuşları web penceresi içindir; terminal istemcisi bunları kullanmaz.
tui-theme-token-surface-0 = Arka plan
tui-theme-token-surface-1 = Paneller
tui-theme-token-surface-2 = Yükseltilmiş yüzeyler
tui-theme-token-border = Çizgiler
tui-theme-token-text = Yazı
tui-theme-token-text-muted = İkincil yazı
tui-theme-token-accent = Vurgu
tui-theme-token-on-accent = Vurgu üzerindeki yazı
tui-theme-token-state-working = Çalışıyor
tui-theme-token-state-needs-you = Sizi bekliyor
tui-theme-token-state-finished = Bitti
tui-theme-token-state-idle = Boşta
tui-theme-token-state-unknown = Bilinmiyor
tui-theme-token-font-ui = Arayüz yazı tipi
tui-theme-token-font-mono = Terminal ve kod yazı tipi
tui-theme-token-text-16 = Yazı boyutu
tui-theme-token-space-1 = Boşluk
tui-theme-token-radius-xs = Köşeler: çok küçük
tui-theme-token-radius-s = Köşeler: küçük
tui-theme-token-radius-m = Köşeler: orta
tui-theme-token-radius-l = Köşeler: büyük
tui-theme-region-sidebar = ajan listesi
tui-theme-region-tab-bar = sekmeler
tui-theme-region-pane-bar = bölme çubukları
tui-theme-region-status-line = durum satırı
tui-theme-region-cards = kartlar
tui-theme-region-inputs = metin alanları
tui-theme-region-buttons = düğmeler
tui-theme-region-agent-entries = ajan yanıtları
tui-theme-region-person-entries = sizin iletileriniz
tui-theme-region-code-blocks = kod blokları
tui-theme-region-part-surface = Arka plan ({ $region })
tui-theme-region-part-text = Yazı ({ $region })
tui-theme-terminal-background = Terminal arka planı
tui-theme-terminal-foreground = Terminal yazısı
tui-theme-terminal-selection = Seçim
tui-theme-terminal-black = Siyah
tui-theme-terminal-red = Kırmızı
tui-theme-terminal-green = Yeşil
tui-theme-terminal-yellow = Sarı
tui-theme-terminal-blue = Mavi
tui-theme-terminal-magenta = Eflatun
tui-theme-terminal-cyan = Camgöbeği
tui-theme-terminal-white = Beyaz
tui-theme-terminal-bright-black = Parlak siyah
tui-theme-terminal-bright-red = Parlak kırmızı
tui-theme-terminal-bright-green = Parlak yeşil
tui-theme-terminal-bright-yellow = Parlak sarı
tui-theme-terminal-bright-blue = Parlak mavi
tui-theme-terminal-bright-magenta = Parlak eflatun
tui-theme-terminal-bright-cyan = Parlak camgöbeği
tui-theme-terminal-bright-white = Parlak beyaz
tui-theme-floor-danger = Hatalar ve tehlike için kırmızı hep aynıdır; gizlenemez ya da kopyalanamaz.
tui-theme-floor-diff-removed = Silinen satırlar hep aynı kırmızıdır.
tui-theme-floor-approval-card = Bir ajandan gelen istek hep aynı görünür; hiçbir tema sorduğunu gizleyemez ya da taklit edemez.
tui-theme-floor-focus-ring = Odak halkası klavyenin nerede olduğunu hep gösterir.
tui-theme-floor-needs-you = "Sizi bekliyor" şeklini, sözcüğünü ve yerini hep korur.
tui-theme-floor-plugin-marker = Bir eklentinin eklediği her şey hep işaretlidir.
tui-theme-error-json = Bu dosya JSON değil: okuma { $line }. satırda durdu (eksik virgül ya da tırnak bir üst satırda olabilir).
tui-theme-error-invalid = Bu bir Agora tema dosyası değil.
tui-theme-error-newer = Bu tema Agora'nın daha yeni bir sürümüyle yapılmış.
tui-theme-error-name = Temanın 1 ile { $max } karakter arasında bir adı olmalı.
tui-theme-error-scheme = Tema "dark" (koyu) mu "light" (açık) mı olduğunu belirtmeli.
tui-theme-error-unknown-field = "{ $field }" bir tema dosyasının parçası değil.
tui-theme-error-unknown-token = "{ $token }" bir tema değeri değil.
tui-theme-error-derived-token = "{ $token }", "{ $base }" değerinden türer: onun yerine "{ $base }" ayarlayın.
tui-theme-error-bad-color = { $label } ("{ $token }") #1a2b3c gibi bir renk olmalı.
tui-theme-error-bad-size = { $label } ("{ $token }") { $min } ile { $max } px arasında olmalı.
tui-theme-error-bad-font = { $label } ("{ $token }") virgülle ayrılmış yazı tipi adlarından oluşmalı.
tui-theme-error-contrast = { $bg } üzerinde { $fg } { $ratio }:1; okunabilir olması için en az { $min }:1 gerekir.
tui-theme-error-seen = { $bg } üzerinde { $fg } { $ratio }:1; görünür olması için en az { $min }:1 gerekir.
tui-theme-error-no-look = Temanın bir "dark" (koyu) veya "light" (açık) bölümü ya da başlangıç olarak bir yerleşik teması ("inherits") olmalı.
tui-theme-error-moved-token = "{ $field }": "{ $token }", "{ $to }" içine yazılır.
tui-theme-error-field-color = "{ $field }", #1a2b3c gibi bir renk olmalı.
tui-theme-error-field-size = "{ $field }", { $min } ile { $max } arasında tam sayı piksel olmalı.
tui-theme-error-field-list = "{ $field }" şunlardan biri olmalı: { $values }.
tui-theme-error-field-line-height = "{ $field }", "normal" ya da { $min } ile { $max } arasında bir sayı olmalı.
tui-theme-error-field-switch = "{ $field }", true ya da false olmalı.
tui-theme-error-field-group = "{ $field }", adlandırılmış değerlerden oluşan bir grup olmalı.
tui-theme-error-unsafe = "{ $field }" bir temada bulunamayacak bir metin içeriyor ("url(", ";" veya "<" gibi): tema yalnızca renk, boyut, listeden sözcük ve yazı tipi adı içerir.
tui-theme-error-floor = "{ $field }" ayarlanamaz. { $reason }
tui-theme-error-text-floor = "{ $field }": hiçbir yazı 12 pikselden küçük değildir, bu yüzden yazı boyutu en az { $min } px olur.
tui-theme-warning-text-lifted = { $from } yazı boyutu bazı yazıları 12 pikselden küçük yapardı: { $to } olarak okunuyor.
tui-theme-error-inherits = "{ $id }" başlangıç alınabilecek bir yerleşik tema değil.
tui-theme-error-too-large = Bu dosya { $max } KiB'tan büyük; bir tema çok daha küçüktür.
tui-theme-error-unreadable = Bu dosya okunamadı.
tui-theme-error-more = …ve { $count } sorun daha.
tui-theme-issue-in-scheme = { $scheme } renklerde: { $text }
# ADR-0068 rung 5: layouts in the terminal client (docs/ux/layout.md, "The terminal client"). The panel names and the presets use the
# web window's words (web.ftl layout-*), so both clients name the same thing the same way.
tui-app-keys-tree-tiled = { $key-commands } komutlar · Enter burada göster · { $key-quit } çık · { $key-panes } bölme · { $key-maximize } büyüt · { $key-layouts } yerleşim · { $key-close-pane } bölmeyi kapat · { $key-next } sizi bekleyen sonraki · y / n cevapla · { $key-start } başlat · { $key-folder } klasör · { $key-stop } durdur · { $key-resume } devam · { $key-changes } değişiklikler · { $key-files } dosyalar · { $key-board } görevler · { $key-remove } kaldır · { $key-ask } onay iste · { $key-devices } cihazlar · Tab sonraki bölüm · { $key-details } ayrıntılar
tui-app-keys-tree-tiled-calm = { $key-commands } komutlar · Enter burada göster · { $key-quit } çık · { $key-panes } bölme · { $key-maximize } büyüt · { $key-layouts } yerleşim · { $key-close-pane } bölmeyi kapat · { $key-next } sizi bekleyen sonraki · { $key-start } başlat · { $key-folder } klasör · { $key-stop } durdur · { $key-resume } devam · { $key-changes } değişiklikler · { $key-files } dosyalar · { $key-board } görevler · { $key-remove } kaldır · { $key-ask } onay iste · { $key-devices } cihazlar · Tab sonraki bölüm · { $key-details } ayrıntılar
tui-app-keys-tree-tiled-viewer = { $key-commands } komutlar · Enter burada göster · { $key-quit } çık · { $key-panes } bölme · { $key-maximize } büyüt · { $key-layouts } yerleşim · { $key-close-pane } bölmeyi kapat · { $key-next } sizi bekleyen sonraki · { $key-changes } değişiklikler · { $key-files } dosyalar · { $key-board } görevler · { $key-ask } onay iste · Tab sonraki bölüm · { $key-details } ayrıntılar
tui-layout-panel-approvals = Sizi bekleyenler
tui-layout-panel-fleet = Genel durum
tui-layout-panel-empty = Boş bölme
tui-layout-panel-conversation = Konuşma
tui-layout-panel-changes = Değişiklikler
tui-layout-panel-files = Dosyalar
tui-layout-panel-manager = Dosya yöneticisi
tui-layout-panel-tasks = Ortak görevler ve dosyalar
tui-layout-panel-agent-tasks = Bir ajanın görevleri
tui-layout-panel-messages = Ekip sohbeti
tui-layout-panel-usage = Kullanım
tui-layout-panel-preview = Önizleme
tui-layout-panel-map = Harita
tui-layout-panel-theme = Tema
tui-layout-panel-plugin = Eklenti
tui-layout-follows-attention = Sizi bekleyeni izler
tui-layout-follows-selection = Seçimi izler
tui-layout-maximized = büyütüldü · { $key-maximize } geri alır
tui-layout-nothing-waiting = Şu an sizi bekleyen yok. Bu bölme bekleyen ilk ajanı gösterir.
tui-layout-nothing-selected = Burada görmek için listeden bir ajan seçin.
tui-layout-empty-hint = Boş bölme. Burada göstermek için listeden bir ajan seçip Enter'a basın.
tui-layout-chat-focus = Bu ajan bir sohbet. Okumak ve yazmak için buraya geçin ({ $key-panes } ya da tıklama).
tui-layout-no-terminal = Bu ajan bir sohbet; terminali yok.
tui-layout-approvals-none = Sizi bekleyen yok.
# A panel of the web window the terminal client does not draw; $panel is its name.
tui-layout-elsewhere = { $panel }: görmek için pencerede açın.
# A panel id no client here knows (a newer version's); $panel is the id as the layout names it.
tui-layout-unknown = Bilinmeyen panel “{ $panel }”: görmek için pencerede açın.
tui-layout-cmd-1x1 = Yerleşim: sekmeli tek bölme ({ $key-layout-1x1 })
tui-layout-cmd-2x1 = Yerleşim: yan yana iki ({ $key-layout-2x1 })
tui-layout-cmd-1x2 = Yerleşim: alt alta iki ({ $key-layout-1x2 })
tui-layout-cmd-2x2 = Yerleşim: dört, 2 × 2 ({ $key-layout-2x2 })
tui-layout-cmd-focus = Yerleşim: bir büyük, üç küçük ({ $key-layout-focus })
tui-layout-cmd-3x2 = Yerleşim: altı, 3 × 2 ({ $key-layout-3x2 })
tui-layout-cmd-maximize = Bu bölmeyi büyüt ({ $key-maximize })
tui-layout-cmd-restore = Yerleşimi geri al ({ $key-maximize })
tui-layout-cmd-split-right = Sağa böl
tui-layout-cmd-split-down = Aşağı böl
tui-layout-cmd-close-pane = Bölmeyi kapat ({ $key-close-pane })
tui-layout-cmd-next-pane = Sonraki bölme ({ $key-pane-next })
tui-layout-cmd-swap = Sonraki bölmeyle yer değiştir
tui-layout-cmd-move = Sonraki bölmeye sekme olarak taşı
tui-layout-cmd-take-out = Sekmelerden çıkar
tui-layout-cmd-wider = Bu bölmeyi genişlet
tui-layout-cmd-narrower = Bu bölmeyi daralt
tui-layout-cmd-taller = Bu bölmeyi uzat
tui-layout-cmd-shorter = Bu bölmeyi kısalt
tui-layout-cmd-show-approvals = Burada göster: Sizi bekleyenler
tui-layout-cmd-show-fleet = Burada göster: Genel durum
tui-layout-cmd-follow-attention = Burada göster: sırada sizi bekleyen
tui-layout-cmd-follow-selection = Burada göster: listede seçilen ajan
tui-layout-cmd-save = Yerleşimi “{ $name }” olarak kaydet
tui-layout-cmd-save-as = Yerleşimi farklı kaydet…
tui-layout-name-title = Yerleşimi kaydet
tui-layout-name-hint = Adı yazıp Enter'a basın. Aynı adlı yerleşimin üzerine yazılır.
tui-layout-cmd-use = “{ $name }” yerleşimini kullan
tui-layout-cmd-delete = “{ $name }” yerleşimini sil
tui-layout-cmd-reset = Yerleşimi sıfırla
# $folder is where the file went (~/.agora/layouts); the web window's Import reads the file as it is.
tui-layout-saved = “{ $name }” yerleşimi { $folder } klasörüne kaydedildi. Web penceresi bu dosyayı içe aktarabilir.
tui-layout-save-failed = “{ $name }” yerleşimi kaydedilemedi.
tui-layout-used = “{ $name }” yerleşimi kullanılıyor.
tui-layout-deleted = “{ $name }” yerleşimi silindi.
tui-layout-delete-failed = “{ $name }” yerleşimi silinemedi.
# $why is one of tui-layout-error-*.
tui-layout-cannot-use = “{ $name }” yerleşimi kullanılamadı: { $why }
tui-layout-error-missing = dosya orada değil.
tui-layout-error-too-large = dosya bir yerleşim olamayacak kadar büyük.
tui-layout-error-unreadable = dosya okunamıyor.
tui-layout-error-json = bu geçerli bir JSON değil, okuma { $line }. satırda durdu (eksik virgül ya da tırnak bir üst satırda olabilir).
tui-layout-error-invalid = bu, bu istemcinin okuyabileceği bir yerleşim değil.
tui-layout-error-field = “{ $field }” eksik ya da yerleşim için geçersiz.
tui-layout-error-newer = daha yeni bir sürümle yapılmış. Kullanmak için güncelleyin.
tui-layout-error-too-deep = çok derin iç içe (en çok 6 düzey).
tui-layout-error-too-many = çok fazla bölmesi var (en çok 32).

## ADR-0090 adım 7: yapılandırılmış bir ajanın konuşması (düşünme, araç durumu, plan adımları, Turu durdur, çalışırken ayarlar).
tui-chat-hint-rich = Bir istek yazıp Enter'a basın · /mode, /model, /effort ya da /set nasıl çalıştığını değiştirir · /stop turu bitirir · /thinking düşünmeyi gösterir · Ctrl-] geri döner
# t-10876: an agent whose machine is away: its chat waits for the machine (the window's prompt-machine-away, terminal-past-away).
tui-chat-away = Makinesinin yeniden bağlanması bekleniyor. Buraya yazdıklarınız korunur; makine geri gelince gönderebilirsiniz · Ctrl-] geri döner
tui-chat-away-kept = { $machine } bağlı değil, bu yüzden hiçbir şey gönderilmedi. Yazdıklarınız korunur: makine geri gelince Enter'a yeniden basın.
tui-shown-when-back = { $machine } geri geldiğinde gösterilir.
tui-chat-thought = düşünüyor (gizli; /thinking gösterir)
tui-chat-thought-plain = düşünüyor (gizli)
tui-chat-thought-shown = düşünme:
## ADR-0090 TUI dilimi 4: bir araç çağrısının yazdığı, satırının altında katlanmış.
tui-chat-output-more = { $count } satır daha (/output hepsini gösterir)
tui-chat-output-rest = { $count } satır daha gösterilmiyor
tui-chat-output-fold = (/output katlar)
tui-chat-output-cut = (çıktının kalanını makine kesti)
tui-chat-queued = (bu tur bitince gönderilir)
tui-chat-images = { $count ->
    [one] 1 görsel ({ $list })
   *[other] { $count } görsel ({ $list })
}
tui-chat-image = { $kind } · { $size }
tui-chat-permission = izninizi istedi
tui-chat-permission-pending = izninizi istiyor
tui-chat-permission-approved = izin verildi
tui-chat-permission-always = her zaman için izin verildi
tui-chat-permission-denied = reddedildi
tui-chat-permission-cancelled = istedi; tur bitmeden kimse yanıtlamadı
tui-chat-effort = efor { $effort }
tui-plan-step-done = ✓ { $text }
tui-plan-step-now = ▸ { $text }
tui-plan-step-todo = · { $text }
tui-tool-status-pending = bekliyor
tui-tool-status-running = çalışıyor
tui-tool-status-done = bitti
tui-tool-status-failed = başarısız
tui-tool-status-stopped = durduruldu
tui-tool-seconds = { $seconds } sn'de
tui-turn-stopped = Tur durduruldu; ajan çalışmayı sürdürüyor ve bekleyen istekler sırayla gönderilecek.
tui-turn-stopped-dropped = Tur durduruldu ve bekleyen istekler bırakıldı; ajan çalışmayı sürdürüyor.
tui-turn-stop-failed = Tur durdurulamadı ({ $code }).
tui-config-confirm = { $option } { $value } olunca ajan size sormadan çalışır. Geçmek için aynı satırı tekrar yazın; makine önce imzalı onayınızı ister.
tui-config-current = { $option } zaten { $value }.
tui-config-unknown = Ajanın “{ $id }” adlı bir ayarı yok. Ayarları: { $ids }
tui-config-values = { $option } şunları alır: { $values }
tui-config-no-effort = Bu ajan çalışırken eforunu sunmuyor; efor ajan başlarken seçilir.
tui-config-approval-needed = Makine geçmeden önce imzalı onayınızı bekliyor: istek görününce yanıtlayın.

## ADR-0066: başlatmanın ayarları (model, çaba, ...).
tui-start-settings-step = Başlatma ayarları ({ $n } / { $total })
tui-start-settings-pick = { $setting }: numarasına basın. Enter varsayılanı korur, Esc başlatmayı iptal eder.
tui-start-settings-pick-last = { $setting }: numarasına basın. Enter { $value } değerini korur (burada son seçiminiz), 1 varsayılanı seçer, Esc başlatmayı iptal eder.
tui-start-settings-type = { $setting }: bir değer yazıp Enter'a basın. Yalnızca Enter { $default } korur; Esc başlatmayı iptal eder.
tui-start-settings-type-last = { $setting }: Enter { $value } değerini korur (burada son seçiminiz). Başka bir değer yazın ya da { $default } için alanı temizleyin; Esc başlatmayı iptal eder.
tui-start-settings-default = varsayılan ({ $value })
tui-start-settings-default-tool = aracın varsayılanı
tui-start-settings-default-word = varsayılan
tui-start-settings-more = n  daha fazla ({ $page } / { $pages })
tui-start-settings-invalid = Bir değer harf ya da rakamla başlar ve yalnızca harf, rakam ve . _ : / @ + - içerir
tui-start-settings-back = Backspace bir önceki ayara döner.

## ADR-0068 karar 6: tuş dosyası (docs/ux/keybindings.md).
tui-keys-refused = Tuş dosyanız (Agora klasöründeki keybindings.json) kullanılmıyor; varsayılan tuşlar geçerli:
tui-keys-error-json = keybindings.json geçerli bir JSON değil: okuma { $line }. satırda durdu (eksik virgül ya da tırnak bir üst satırda olabilir).
tui-keys-error-too-big = keybindings.json çok büyük (en çok 64 KB).
tui-keys-error-shape = keybindings.json bu istemcinin okuyabildiği bir tuş dosyası değil.
tui-keys-error-newer = keybindings.json daha yeni bir sürümle yapılmış. Kullanmak için güncelleyin.
tui-keys-error-too-many = keybindings.json çok fazla komut içeriyor (en çok 200).
tui-keys-error-unreadable = keybindings.json okunamadı.
tui-keys-error-field = Bilinmeyen alan “{ $field }”.
tui-keys-error-command = “{ $command }” bir komut adı değil.
tui-keys-error-request = “{ $command }”: bir istek kendi başına yanıtlanır, asla bir dosyadaki tuşla değil.
tui-keys-error-fixed-command = “{ $command }” tuşlarını korur; değiştirilemezler.
tui-keys-error-twice = “{ $command }” iki kez yazılmış.
tui-keys-error-too-many-keys = “{ $command }” için çok fazla tuş var (en çok 4).
tui-keys-error-key = { $command } için “{ $key }” bir tuş değil.
tui-keys-error-fixed-key = { $command } için { $key } olduğu gibi kalır ({ $reason }).
tui-keys-error-more = … ve { $count } hata daha.
tui-keys-fixed-safe-mode = güvenli kip
tui-keys-fixed-navigation = pencerede gezinmek
tui-keys-fixed-terminal = terminalde kopyalama, bulma ve yapıştırma
tui-keys-fixed-editing = metin düzenleme
tui-keys-kept-answers = { $command } için { $key } burada kullanılmıyor: terminal istemcisinde bir isteği yanıtlar.
tui-keys-kept-moving = { $command } için { $key } burada kullanılmıyor: terminal istemcisinde pencerede gezinir.
tui-keys-unknown = Web penceresi için saklandı, burada kullanılmıyor: { $commands }

# M6.7: bir ajan bitirdiğinde ya da sizi beklediğinde zil ve masaüstü bildirimi, bitti işareti.
tui-alert-title = Agora
tui-alert-finished = { $agent } bitirdi
tui-alert-needs-you = { $agent } sizi bekliyor
tui-alert-finished-unnamed = Bir ajan bitirdi
tui-alert-needs-you-unnamed = Bir istek sizi bekliyor
tui-app-cmd-bell-off = Zili kapat (bir ajan bitirdiğinde ya da sizi beklediğinde)
tui-app-cmd-bell-on = Zili aç (bir ajan bitirdiğinde ya da sizi beklediğinde)
tui-bell-on = Bir ajan bitirdiğinde ya da sizi beklediğinde zil çalar.
tui-bell-off = Zil kapalı. Liste, biten ya da sizi bekleyen ajanları yine işaretler.
tui-settings-not-kept = { $file } dosyasına kaydedilemedi; çıkana kadar geçerli.
tui-finished-unseen = ✓ Siz bakmıyorken bitti. Açınca bu işaret kalkar.
# ADR-0192: the owner can message everyone from Team chat.
tui-everyone-open = B  Herkese mesaj gönder
tui-everyone-title = Herkese mesaj gönder · Kimlikleri boşlukla ayırın
tui-everyone-all = Tümü
tui-everyone-projects = Projeler  { $value }
tui-everyone-machines = Makineler  { $value }
tui-everyone-kinds = Ajan türleri  { $value }
tui-everyone-keep = Çevrimdışı makineler için saklama süresi  { $value }
tui-everyone-text = Mesaj  { $value }
tui-everyone-wake = Boştaki ajanlara şimdi bildir  { $value }
tui-everyone-on = Açık
tui-everyone-off = Kapalı
tui-everyone-preview = Şu anda çevrimiçi · { $machines } makinede { $agents } çalışan ajan
tui-everyone-invalid = Filtreleri ve süreyi (5m ile 24h arası) kontrol edin.
tui-everyone-keys = ↑↓ Alan · Boşluk Aç/kapat · Mesajda Enter Gözden geçir · Esc İptal
tui-everyone-confirm = Boşluk İleri · b Geri · Son sayfada y Gönder · Esc Düzenle
# M8.9: the team chat and the map panels in the terminal client.
tui-messages-none = Henüz mesaj yok. Ajanlar birbirine yazdığında buradan izleyebilirsiniz.
tui-messages-from-to = { $from } → { $to }
tui-messages-between = makineler arası
tui-messages-via = bildiren: { $machine }
tui-ago = { $unit ->
        [s] { $n } sn
        [min] { $n } dk
        [h] { $n } sa
       *[d] { $n } gün
    } önce
# t-935: changed with the English text; needs a native read.
tui-map-hub = Agora'nız · { $machines } makine · { $agents } ajan
tui-map-traffic = { $count } mesaj
# M8.9: the Usage panel in the terminal client (no money anywhere; plan limits as the tools reported them, ADR-0091).
tui-usage-none = Henüz kullanım yok. Ajanlar bildirdiğinde token, bağlam ve plan limitleri burada görünür.
tui-usage-totals = { $tokens } token · { $agents } ajan
tui-usage-by-machine = Makineye göre
tui-usage-by-project = Projeye göre
tui-usage-machine = { $tokens } · { $agents } ajan
tui-usage-context = bağlam %{ $percent }
tui-usage-limits = Plan limitleri
tui-quota-window-five-hour = Beş saat
tui-quota-window-seven-day = Yedi gün
tui-quota-window-minutes = { $minutes } dakika
tui-quota-resets = { $time } içinde sıfırlanır
tui-quota-stale = güncel değil
tui-quota-reset = Sıfırlandı
tui-quota-reset-note = henüz yeni okuma yok
tui-quota-same-account = Aynı hesap: bu makineler aynı sınırları bildiriyor.
tui-quota-unknown = Bu araçtan limit bilgisi yok: { $kinds }
tui-quota-span-days = { $days } gün { $hours } sa
tui-quota-span-hours = { $hours } sa { $minutes } dk
tui-quota-span-minutes = { $minutes } dk
# M8.9: the Shared tasks panel in the terminal client (read-only; the board opens with b).
tui-tasks-none = Henüz görev yok. Ajanların bir projeye eklediği görevler burada görünür.
tui-tasks-give = Ajan listesinde { $key-board } tuşu, seçili ajanın proje görevlerini açar.
# M8.9: the board's Review column (ADR-0125), subtasks (ADR-0126) and the files its agents hold, as the web board shows them.
tui-board-col-review = İnceleme ({ $count })
tui-board-col-review-empty = İnceleme bekleyen görev yok.
tui-board-part-of = üst görev: { $parent }
tui-board-held = Tutulan dosyalar ({ $count })
# M8.9: reading a report on the board and the owner's decision (ADR-0125).
tui-report-title = Rapor: { $task }
tui-report-no-summary = Ajan özet yazmadı.
tui-report-refs = Kaynaklar:
tui-report-waits = Henüz kabul edilmemiş bir göreve dayanıyor: önce onu kabul edin.
tui-report-keys = a kabul et (Bitti) · x bekleyenlere geri gönder · q geri
tui-report-keys-flow = a kabul et (Bitti) · x düzeltme için geri gönder · q geri
tui-report-keys-note = a kabul et (Bitti) · x bekleyenlere geri gönder · X gerekçeyle geri gönder · q geri
tui-report-keys-flow-note = a kabul et (Bitti) · x düzeltme için geri gönder · X gerekçeyle geri gönder · q geri
tui-report-keys-read = q geri
tui-report-only = Okunacak raporu yalnızca İnceleme'deki bir görev taşır.
tui-report-read-failed = Rapor yüklenemedi. Tekrar deneyin.
tui-report-failed = Görev listesi bu işlemi reddetti ({ $code }).
# t-935: changed with the English text; needs a native read.
tui-report-forbidden = Raporları yalnızca Agora'nızın sahibi okur ve karara bağlar.
tui-report-accepted = Kabul edildi: görev bitti.
tui-report-returned = Geri gönderildi: görev yeniden bekleyenlerde.
tui-report-return-note-input = Neden? (isteğe bağlı) Sonraki ajan okur.
tui-report-return-note-keys = Enter gönder · Esc geri
tui-report-return-note-long = Çok uzun; eklenmedi.
tui-report-return-note-control = Sekme karakterlerini ve diğer görünmez karakterleri kaldırın.
tui-report-returned-flow = Düzeltme için geri gönderildi.
# M8.9: task handoff deliveries on the terminal client's board (ADR-0121).
tui-board-handoff-pending = { $name } için görev devri bekliyor
tui-board-handoff-delivered = Görev devri { $name } alıcısına ulaştı
tui-board-handoff-failed = { $name } için görev devri başarısız oldu
tui-board-handoff-unresolved = { $name } için görev devri doğrulanamadı
tui-board-handoff-acknowledged = { $name } için doğrulanamayan devir görüldü
tui-board-handoff-acknowledge = u ile gördüğünüzü işaretleyin
tui-board-handoff-history = { $count } önceki devir
tui-board-handoff-acknowledged-now = Doğrulanamayan devir görüldü olarak işaretlendi; kuyruktaki yeri boşaldı.
tui-board-handoff-none = Bu görevde görüldü olarak işaretlenecek doğrulanamayan devir yok.
# M8.9: an agent's helper permissions in the terminal client (ADR-0057, ADR-0119).
tui-app-cmd-helpers = Ajanın yardımcı izinleri
tui-helpers-title = { $agent } sormadan neleri başlatabilir
tui-helpers-none = Hiçbir şey: başlattığı her yardımcı için sorulur.
tui-helpers-any-kind = herhangi bir ajan
tui-helpers-local = kendi makinesinde { $folder } içinde { $kind }, { $remaining } tane daha
tui-helpers-standing = { $machine } üzerinde { $folder } içinde { $kind }, aynı anda en çok { $max } ({ $free } boş)
tui-helpers-partial = Bir makine yanıt vermedi: onun tuttukları listede yok.
tui-helpers-keys = ↑↓ seç · x geri al · r yeniden sor · q geri
tui-helpers-keys-empty = r yeniden sor · q geri
tui-helpers-revoked = Geri alındı: ajan bir sonrakini yeniden soracak.
# M8.9: accepted-task notices in the terminal client's team chat (ADR-0130).
tui-notice-accepted = görev kabul edildi
tui-notice-yours = Verdiğiniz bir görev
tui-notice-unseen = Bu pencerenin henüz görmediği bir görev
tui-notice-flow = Akış { $flow }
tui-notice-flow-to = size
# M8.9: the Changes panel in the terminal client.
tui-changes-asking = Makinesine nelerin değiştiği soruluyor…
tui-changes-hidden = içerik gizli: bir sır içeriyor olabilir
tui-changes-unread = okunmadı: tek seferde okunamayacak kadar çok değişiklik
tui-changes-whole = Ajan listesinde { $key-changes }, değişikliklerin tamamını gösterir.
# M8.9: a shared board's owner settings in the terminal client (ADR-0130, ADR-0131).
tui-settings-title = Proje ayarları: { $project }
tui-settings-dispatcher = Görevi bir ajana veren kişiye, görev kabul edilince haber ver
tui-settings-channel = Kabul edilen görevlerin kanalı ·
tui-settings-nowhere = yok
tui-settings-pickup = Boştaki ajanlar işaretli görevleri alır, şunlardan:
tui-settings-machine = { $name } makinesi
tui-settings-kind = { $kind } ajan türü
tui-settings-no-channels = Henüz kanal yok. Bu projedeki bir ajan bir #kanala yazınca burada çıkar.
tui-settings-none-seen = Bu projede henüz bir makine ya da ajan türü görülmedi.
tui-settings-paused-review = Duraklatıldı: bu projede inceleme kapalı.
tui-settings-paused-shared = Duraklatıldı: bu proje yalnızca bir makinede.
tui-settings-paused = Şimdilik duraklatıldı.
tui-settings-hint = Sunmak için Bekleyen sütunundaki bir görevi m ile işaretleyin. Sormadan çalışan bir ajan hiçbirini almaz.
tui-settings-keys = ↑↓ seç · Enter ya da Boşluk değiştir · q geri
# t-935: changed with the English text; needs a native read.
tui-settings-forbidden = Görev listesinin ayarlarını yalnızca Agora'nızın sahibi değiştirebilir.
tui-settings-saved = Kaydedildi.
tui-board-offered = boştaki ajanlara sunuldu
tui-board-offered-now = Boştaki ajanlara sunuldu.
tui-board-unoffered-now = Artık boştaki ajanlara sunulmuyor.
# M8.9: the Conversation panel in the terminal client.
tui-layout-conversation-terminal = Bu ajan bir terminalde çalışıyor: onu bir ajan ya da terminal bölmesinde gösterin.
# M8.9: terminal istemcisinde Dosyalar ve Dosya yöneticisi panelleri.
tui-panel-files-asking = Makinesinden klasör isteniyor…
# t-935: changed with the English text; needs a native read.
tui-panel-files-nowhere = Bu ajanın listelenecek bir klasörü ya da çalışma alanı yok.
tui-panel-files-changed = değişti
tui-panel-files-open = Ajan listesinde { $key-files }, dosyalara göz atar.
tui-manager-name = Ad
tui-manager-size = Boyut
tui-manager-count = { $folders } klasör, { $files } dosya, { $size }
tui-manager-changed = * değişen dosyalar içerir

# ADR-0064 decision 3 (t-617): cleaning up a machine's workspaces from the terminal client.
tui-app-cmd-workspaces = Bir makinedeki çalışma alanlarını temizle…
tui-workspaces-title = { $name } makinesindeki çalışma alanlarını temizle
tui-workspaces-none = { $name }, biten ajanlardan kalan çalışma alanı tutmuyor.
tui-workspaces-can-go = { $count ->
        [one] Gidebilir (1): hiçbir şey kaybolmaz
       *[other] Gidebilir ({ $count }): hiçbir şey kaybolmaz
    }
tui-workspaces-stays = { $count ->
        [one] Kalır (1)
       *[other] Kalır ({ $count })
    }
tui-workspaces-kept-in-use = orada bir ajan çalışıyor ya da içindeki bir şey bir programda açık
tui-workspaces-kept-changes = commit edilmemiş değişiklikleri ya da Git'in değişiklik denetiminde atlayabileceği dosyaları var
tui-workspaces-kept-submodules = çalışma kopyası bulunan bir alt modül ya da saklanan alt modül verisi var
tui-workspaces-kept-unmerged = diğer yerel dallarda ve uzak depo izleme dallarında bulunmayan commit'leri olabilir
tui-workspaces-kept-links-moved = Git bağlantıları değişmiş, bu yüzden dokunulmuyor
tui-workspaces-kept-moved = artık oluşturulduğu yerde değil
tui-workspaces-kept-git-failed = Git cevap veremedi
tui-workspaces-kept-ignored = Git'in yok saydığı ve kaybolacak dosyalar tutuyor
tui-workspaces-kept-other = kalır
tui-workspaces-key-remove = { $count ->
        [one] y  gidebilecek olanı kaldır ({ $size } açılır)
       *[other] y  gidebilecek { $count } tanesini kaldır ({ $size } açılır)
    }
tui-workspaces-key-build = b  kalanların yalnızca derleme çıktısını temizle ({ $size } açılır)
tui-workspaces-key-machine = m  başka bir makine
tui-workspaces-key-keep = başka herhangi bir tuş hepsini tutar
tui-workspaces-done = { $kept ->
        [0] Tamam. { $size } açıldı.
       *[other] Tamam. { $size } açıldı; { $kept } tanesi kaldı (makine nedenini söyledi).
    }
tui-app-cmd-remove-workspace = Seçili ajanın çalışma alanını kaldır…
tui-workspaces-not-made = Seçili ajan çalışıyor ya da klasörünü makinesi oluşturmadı; bu yüzden burada kaldırılacak bir çalışma alanı yok.
tui-workspaces-nowhere = Buradaki hiçbir makine çalışma alanlarını terminal istemcisinden temizleyemiyor (orada daha yeni bir Agora gerekir).
tui-workspaces-role = Bir makinenin çalışma alanlarını yalnızca sahip temizleyebilir.
tui-workspaces-failed = Makine temizlemedi ({ $code }). Yeniden deneyin.
tui-workspaces-failed-unsupported = Bu makinede buradan temizleyemeyen eski bir Agora çalışıyor. Makinede `agora workspaces clean` kullanın.
tui-workspaces-failed-forbidden = Bir makinenin çalışma alanlarını yalnızca sahip temizleyebilir.
tui-workspaces-failed-unknown = Bir çalışma alanı artık makinenin oluşturduğu biri değil. Listeyi yeniden açın.
tui-workspaces-failed-offline = Makineye şu an ulaşılamıyor.

tui-chat-archive-title = Önceki kayıtlı oturum
tui-chat-archive-keys = Kaydırmak için ↑ ↓ veya PgUp PgDn · Kapatmak için Esc
tui-chat-archive-unavailable = Görüntülenebilecek önceki bir kayıtlı oturum yok.
tui-chat-archive-refused = Bu konuşmayı okuma izniniz yok.
tui-chat-archive-old = O makinedeki Agora bunu göstermek için çok eski. Orada güncelleyin.
tui-chat-archive-gone = O makinede bu ajan artık yok.
tui-chat-archive-changed = Kayıtlı oturum değişti. Bu görünümü kapatıp yeniden açın.
tui-chat-archive-failed = Kayıtlı oturum yüklenemedi.

tui-board-anchor-unavailable = Kayıtlı bağlam kullanılamıyor
tui-board-anchor-conversation = Görev verildiğindeki konuşma
tui-board-anchor-history = Görev verildiğindeki geçmiş

# ADR-0150: seçili ajanın son yanıtı, tam ekran; yalnızca c ile kopyalanır (t-946).
tui-last-reply-title = { $agent } ajanının son yanıtı
tui-last-reply-size = { $lines } satır, { $count } karakter
tui-last-reply-length = { $count } karakter
tui-last-reply-lines-warning = { $lines } satırı var. Bir kabuğa yapıştırılırsa her satır bir komut olarak çalışır.
tui-last-reply-ends-with-break = Bir satır sonuyla bitiyor: kabuğa yapıştırılırsa hemen çalışır.
tui-last-reply-cut = Bu yanıt daha uzun: burada yalnızca ilk 256 KB'ı var.
tui-last-reply-refused = Gizli ya da yön değiştiren karakterler içeriyor (kod olarak gösterildi), bu yüzden kopyalanamaz.
tui-last-reply-keys = c kopyala · j/k satır · Boşluk/b sayfa · q geri
tui-last-reply-keys-refused = j/k satır · Boşluk/b sayfa · q geri
tui-last-reply-copied = Son yanıt kopyalandı ({ $count } karakter).
tui-last-reply-none = { $agent } henüz kopyalanacak bir yanıt yazmadı.
tui-last-reply-unsupported = Agora bu türden bir ajanın yanıtlarını henüz okuyamıyor.
tui-last-reply-old = O makinede yanıtları okuyamayan eski bir Agora çalışıyor. Üzerindeki Agora'yı güncelleyin.
tui-last-reply-failed = Yanıt okunamadı ({ $code }).

# ADR-0148: ortak görev listesi ve geçmişi.
tui-task-create-key = N görev ekle
tui-task-detail-key = d ayrıntılar
tui-task-title-input = Yeni görev · Başlık
tui-task-detail-input = Açıklama (isteğe bağlı, birden çok satır için yapıştırın)
tui-task-priority-input = Öncelik · 0–4 seç · Esc iptal
tui-task-priority-none = Öncelik yok
tui-task-priority-low = Düşük
tui-task-priority-normal = Normal
tui-task-priority-high = Yüksek
tui-task-priority-urgent = Acil
tui-task-labels-input = Etiketler (isteğe bağlı, virgülle ayırın)
tui-task-dependencies-input = Önce bitmesi gereken görevler (isteğe bağlı, kimlikleri virgülle ayırın)
tui-task-id-input = Görev kimliği
tui-task-id-invalid = Geçerli bir görev kimliği girin.
tui-task-edit-keys = Enter ileri · Esc iptal
tui-task-input-limit = Alan çok uzun. Devam etmek için metni kısaltın.
tui-task-title-limit = 1–512 bayt arası bir başlık girin.
tui-task-detail-limit = Açıklama en fazla 16 KiB olabilir.
tui-task-label-limit = Her biri en fazla 32 bayt olan sekiz etiket kullanın. Gizli karakter kullanmayın.
tui-task-dependencies-limit = En fazla 32 geçerli görev kimliği girin.
tui-task-create-confirm = “{ $title }” görevi { $project } projesinin görev listesine eklensin mi?
tui-task-confirm-keys = y onayla · Esc iptal
tui-task-take-back-confirm = “{ $title }” geri alınıp bekleyen görevlere taşınsın mı?
tui-task-take-back-confirm-flow = “{ $title }” geri alınsın mı?
tui-task-created = Görev eklendi.
tui-task-taken-back = Görev bekleyen görevlere döndü.
tui-task-taken-back-flow = Görev geri alındı.
tui-task-claim-changed = Atama değişti. Görevin ayrıntılarını yeniden açıp kontrol edin.
tui-task-read-failed = Görev ayrıntıları alınamadı.
tui-task-detail-title = Görev ayrıntıları · { $title }
tui-task-detail-keys = ↑↓ kaydır · Boşluk/b sayfa · q geri
tui-task-detail-flow-keys = t Sıradaki’ye taşı · ↑↓ kaydır · Boşluk/b sayfa · q geri
tui-task-flow-return-confirm = “{ $title }” Sıradaki’ye taşınsın mı?
tui-task-flow-returned = Görev Sıradaki sütununa taşındı.
tui-task-detail-owner-keys = t geri al · ↑↓ kaydır · Boşluk/b sayfa · q geri
tui-task-labels = Etiketler · { $labels }
tui-task-created-by = Oluşturan { $name }
tui-task-release-reason = Geri bırakıldı · { $reason }
tui-task-dependencies = Bağlı olduğu görevler · { $ids }
tui-task-archived-dependency = Arşivlenmiş bir görevi bekliyor
tui-task-waits-on-review = Bir incelemeyi bekliyor
tui-task-flow = Akış · { $name } · { $state }
tui-task-flow-step = Adım · { $step }
tui-task-flow-waits-for = { $who } bekleniyor
tui-task-review-of = { $id } görevinin incelemesi
tui-task-flow-your-review = İncelemenizi bekliyor
tui-task-flow-wait-check = Denetim bekleniyor
tui-task-flow-wait-hours = { $hours } sa
tui-task-flow-wait-seconds = { $seconds } sn
# The terminal and window load separate catalogs. Keep these flow messages in sync with web.ftl.
tui-flow-step-wait-reported = Raporlanmasını bekle
tui-flow-step-wait-given-back = Geri verilmesini bekle
tui-flow-step-wait-review-decided = İncelemenin karara bağlanmasını bekle
tui-flow-run-waiting-you = Sizi bekliyor
tui-flow-use-up-to = en çok { $limit }
tui-flow-plan-limit = { $who }: plan sınırı ({ $window }), { $time } sonra sıfırlanır
tui-task-flow-went-back = { $count } kez geri döndü
tui-task-flow-note = Son not
tui-task-flow-output = Denetim çıktısı
tui-task-flow-state-running = Çalışıyor
tui-task-flow-state-waiting = Bekliyor
tui-task-flow-state-paused = Duraklatıldı
tui-task-flow-state-ended = Bitti
tui-task-flow-state-unknown = Bilinmiyor
tui-task-flow-pause-tasks = Akış görev sınırına ulaştı. Devam etmek için akışın sahibi aynı akışı yeniden kurmalı. Kurarken sınırı artırabilir.
tui-task-flow-pause-steps = Bu görev adım sınırına ulaştı. Devam etmek için akışın sahibi aynı akışı yeniden kurmalı. Kurarken sınırı artırabilir.
tui-task-flow-pause-checks = Akış saatlik denetim sınırına ulaştı. Kendiliğinden devam etmez. Sahibi bir saat sonra aynı akışı yeniden kurabilir. Daha erken devam etmek için kurulumda sınırı artırabilir.
tui-task-flow-pause-expired = Akışın süresi doldu. Sahibi süreyi seçip aynı akışı yeniden başlatabilir.
tui-task-flow-pause-untaken = Birkaç denemeden sonra makine hâlâ akışı kabul etmedi. Denetim başlamadı.
tui-task-flow-pause-not_allowed = Makine artık akışın bu ajana iş vermesine izin vermiyor.
tui-task-flow-pause-earlier = Makine incelemeden dönen işi almadı. Eski bir sürüm kullanıyor olabilir.
tui-task-flow-pause-timeout = Denetim süre sınırını aştığı için durduruldu. Değişiklik yapmış olabilir.
tui-flow-hand = Aynı anda { $count }/{ $max }
tui-flow-hand-you = { $count } sizi bekliyor
tui-flow-hand-paused = { $count } duraklatıldı
tui-flow-hand-all = Hepsi duraklatıldı
tui-task-flow-pause-lost = Makine bir denetimin sonucunu bildirmedi. Sahibi aynı akışı yeniden başlattığında o denetim tekrarlanır.
tui-task-flow-pause-stopped = Devam etmek için akışın sahibi aynı akışı yeniden başlatabilir.
tui-task-flow-pause-inconsistent = Akış ile kart artık uyuşmuyor. Akışın sahibi önce kartı kontrol etmeli. Ardından bu görev için akışı durdurabilir veya aynı akışı yeniden kurabilir.
tui-task-flow-pause-refused = Bir adım reddedildi ya da tamamlanamadı. İş İnceleme sütununda bekliyorsa kendiniz kabul edin veya geri gönderin. Bu adım bir denetimse çalışmış ve değişiklik yapmış olabilir. Akışın sahibi yeniden denemeden önce hangi işlemlerin gerçekleştiğini kontrol etmeli.
tui-task-flow-pause-confinement = Makine ajanın kısıtlamalarıyla denetimi çalıştıramadı. Akışın sahibi önce ajanı, ardından aynı akışı yeniden başlatabilir. Ajanı yeniden başlatmak mevcut oturumunu sonlandırır.
tui-task-flow-pause-checkout = Makine denetim için ajanın klasörünü kullanamadı. Görev artık başka bir ajandaysa İnceleme sütununda görevi kabul edin veya geri gönderin. Ardından aynı akışı web penceresinde yeniden başlatın. Değilse akışın sahibi klasörü kontrol edip akışı orada yeniden başlatabilir.
tui-task-flow-pause-start = Makine denetimi başlatamadı veya izleyemedi. Denetim çalışmış ve değişiklik yapmış olabilir. Akışın sahibi aynı akışı yeniden başlatmadan önce hangi işlemlerin gerçekleştiğini ve komutun makinede bulunup bulunmadığını kontrol etmeli.
tui-task-history = Görev geçmişi
tui-task-history-empty = Henüz geçmiş kaydedilmedi.
tui-task-history-unknown = Görev güncellendi
tui-task-history-created = Oluşturuldu
tui-task-history-edited = Düzenlendi
tui-task-history-claimed = Üstlenildi
tui-task-history-dispatched = Bir ajana verildi
tui-task-history-handed-off = Devredildi
tui-task-history-released = Bekleyen görevlere döndü
tui-task-history-completed = Tamamlandığı bildirildi
tui-task-history-accepted = Kabul edildi
tui-task-history-returned = İncelemeden döndü
tui-task-history-archived = Arşivlendi
tui-task-history-restored = Arşivden çıkarıldı
tui-task-history-taken-back = Geri alındı
tui-task-history-dispatch-failed = Atama başarısız oldu
tui-task-history-leader-changed = Yeniden açık · lider değişti
tui-task-history-flow-stopped = Yeniden açık · akış durduruldu
tui-task-history-expired = Yeniden açık · atamanın süresi doldu
tui-task-history-refused = Yeniden açık · atama reddedildi
tui-task-history-not-delivered = Ajana haber verilmeden önce Agora yeniden başladı
tui-task-history-checkpoint = Ara kayıt yazıldı
tui-task-history-transferred = Ara kaydında devredildi
tui-task-history-staged = Bekleyen ile Sıradaki arasında taşındı
tui-task-history-reopened = Yeniden açıldı
tui-task-history-marked-done = Bitti olarak işaretlendi
tui-task-history-sent-to-review = İncelemeye gönderildi
tui-task-history-flow-step = Akış adımı
tui-flow-word-taken = Akış bu kartı aldı.
tui-flow-word-given = Kart bir ajana verildi.
tui-flow-word-reopened = Kart yeniden çalışılmak üzere açıldı.
tui-flow-word-messaged = Mesaj gönderildi.
tui-flow-set-aside = Akış kenara ayırdı
tui-flow-word-set_aside = Akış kenara ayırdı.
tui-flow-word-moved = Akış kartı taşıdı.
tui-flow-word-passed = Denetim başarılı oldu.
tui-flow-word-failed = Denetim başarısız oldu.
tui-flow-word-decided_before = Bu iş için daha önce karar verildiğinden adım atlandı.
tui-flow-word-handed_on = Kart başka bir ajana devredildi. Akış yeni ajanla devam ediyor.
tui-flow-word-agent_not_confirmed = Akış onaylanırken kartı alan ajan onaya dahil edilmedi. Akış bu kartta durdu.
tui-flow-word-not_delivered = Kart ajana ulaşmadı. Yeniden açıldı.
tui-flow-word-open = Kart açıktı.
tui-flow-word-held = Kart bir ajandaydı.
tui-flow-word-reported = Ajan işi tamamladığını bildirdi.
tui-flow-word-given_back = Geri verildi.
tui-flow-word-sent_to_review = Görevi bir kişi İnceleme’ye gönderdi; akış bu iş için hiçbir ajana sormaz.
tui-flow-word-review_withdrawn = İncelemeyi bir kişi üstlendi; akış denetçiye sormaz.
tui-flow-word-left = İnceleme yanıtsız kaldı.
tui-flow-word-review_accepted = İş kabul edildi.
tui-flow-word-review_returned = İş düzeltme için geri gönderildi.
tui-flow-word-gone = Kart akıştan çıktı.
tui-flow-word-next = Akışın bu kartla işi bitti.
tui-flow-word-returned = İş düzeltme için geri gönderildi. Akış bu kartta durdu.
tui-flow-word-blocked = Akış devam edemedi.
tui-flow-word-task_gone = Kart artık bu akışta değil.
tui-flow-word-stopped = Bu kart için akış durduruldu.
tui-flow-word-unknown = Akış bir adım attı.
tui-flow-word-went-back = Akış { $n } kez geri gitti.
tui-flow-word-step = Adım: { $step }
tui-task-history-assignee = Atanan { $name }
tui-task-history-by-leader = { $former ->
    [yes] { $leader } (eski lider) tarafından, sizin izninizle
   *[other] { $leader } tarafından, sizin izninizle
}
tui-task-history-age = { $unit ->
        [s] { $n } sn
        [min] { $n } dk
        [h] { $n } sa
       *[d] { $n } gün
    } önce
tui-task-confirm-narrow = Görev onayını okumak için pencereyi büyütün.
tui-app-cmd-rename-machine = Bu makineyi adlandır
tui-rename-title = { $machine } için ad
tui-rename-keys = Enter kaydeder · Esc adı olduğu gibi bırakır · boş bırakmak adı kaldırır
tui-rename-role = Makineyi yalnızca sahip adlandırabilir. Hiçbir şey gönderilmedi.
tui-rename-nowhere = Önce bir ajan ya da makine seçin, sonra makinesini adlandırın.
tui-rename-done = Makinenin adı artık { $name }.
tui-rename-cleared = { $machine } makinesinin özel adı kaldırıldı.
tui-rename-failed = Makine adlandırılamadı ({ $code }).
tui-rename-old-hub = Agora’nız henüz makineleri adlandıramıyor. Önce onu güncelleyin.

## ADR-0134 (t-6790): bir başlatmanın hangi hesapla açılacağı, pencerenin başlatması gibi sorulur.
tui-start-account-pick = Hangi hesapla başlasın? Enter ilkini korur.
tui-start-account-machine = Bu makinenin seçimi ({ $label })
tui-start-account-machine-unknown = Bu makinenin seçimi
tui-start-account-own = Aracın kendi oturum açması
tui-start-account-row = { $label } ({ $status })
tui-start-account-status-ready = oturum açık
tui-start-account-status-needs-login = oturum açılması gerekiyor
tui-start-account-status-unknown = denetlenmedi
tui-start-account-status-unavailable = denetlenemiyor
tui-start-account-needs-login = Oturum açılması gereken bir hesap: o makinede agora node account login { $id } komutunu çalıştırın
tui-start-account-failed = Bu makinenin hesapları listelenemedi ({ $code }). Bu makinenin seçimiyle başlıyor.
tui-start-account-refused = Ajan o hesapla başlatılmadı. Yerine başka bir şey kullanılmadı.

# t-10875: İnceleme sütununda birkaç raporu birlikte kabul etme (pencerenin board-batch-* metinleri).
tui-batch-start-key = Boşluk birkaçını seç
tui-batch-keys = { $count } seçildi · Boşluk seç · * hepsi ya da hiçbiri · A kabul et · Esc seçmeyi bırak
tui-batch-review-only = Yalnızca İnceleme'de bekleyen bir rapor seçilebilir.
tui-batch-none = Henüz bir şey seçilmedi.
tui-batch-no-key = Bu listedeki kararlar bu konsolun anahtarıyla imzalanır. Anahtar okunamadı.
tui-batch-confirm-title = { $count } görev kabul edilsin mi?
tui-batch-confirm-body = Her rapor, seçtiğiniz andaki haliyle kabul edilir. O zamandan beri değişen bir rapor kabul edilmez, atlanır.
tui-batch-note-done = Bu { $count } görev Bitti'ye geçer.
tui-batch-note-waits = Bunlara dayanan görevler de ardından kabul edilebilir.
tui-batch-note-quiet = Ajanlara istem gitmez. Geri gönderme yine tek tek yapılır.
tui-batch-confirm-keys = y { $count } görevi kabul et · r raporları oku · başka bir tuş seçmeye devam eder
tui-batch-read-keys = Rapor { $at } / { $total } · Boşluk sonraki · q listeye dön
tui-batch-running = Kabul ediliyor… { $done } / { $total }
tui-batch-row-accepted = Kabul edildi
tui-batch-row-not = Kabul edilmedi
tui-batch-row-next = Sırada
tui-batch-running-keys = s durdur: kabul edilmiş olanlar kalır
tui-batch-result-title = { $total } görevin { $done } tanesi kabul edildi
tui-batch-result-body = { $count } tanesi kabul edilmedi ve seçili kaldı.
tui-batch-result-all = Hepsi Bitti'de.
tui-batch-why-stale = Siz seçtikten sonra daha yeni bir rapor geldi. Önce onu okuyun.
tui-batch-why-gone = Artık İnceleme'de değil.
tui-batch-why-grant = Makinesi önce buna izin vermenizi istiyor. Yanıtlayın, sonra yeniden kabul edin.
tui-batch-why-refused = Bu görev listesinde karar veremezsiniz.
tui-batch-why-blocked = Henüz kabul edilmemiş bir göreve dayanıyor.
tui-batch-why-failed = Kaydedilemedi. Tekrar deneyin.
tui-batch-why-unsent = Gönderilmedi: siz önce durdurdunuz.
tui-batch-result-keys = Görev listesine dönmek için bir tuşa basın.

# A waiting message the node dropped, or whose send ended without an answer: its saved words remain readable.
tui-notice-queue_dropped-one = (Bekleyen bir istem gönderilmedi: tur iptal edilip bekleyenler silindi, ajan kapandı ya da istem gönderilemedi.)
tui-notice-queue_dropped = (Bekleyen { $count } istem gönderilmedi: tur iptal edilip bekleyenler silindi, ajan kapandı ya da bir istem gönderilemedi.)
tui-notice-prompt-words = Mesajınız: { $text }
tui-notice-prompt-cut = (Bu mesajın sonu saklanmadı.)
tui-notice-prompt-images = { $count ->
    [one] (İçerdiği görsel saklanmadı.)
   *[other] (İçerdiği { $count } görsel saklanmadı.)
}

tui-start-uncertain = Ajan başlamış olabilir. Yenisini başlatmadan önce ajan listesine bakın.
tui-resume-uncertain = Ajan devam etmiş olabilir. Ajan listesine bakın.
tui-request-uncertain = İsteğiniz ulaşmış olabilir. Yeniden istemeden önce diğer cihazınıza bakın.
tui-revoke-uncertain = İzin geri alınmış olabilir. Listeyi yenilemek için { $refresh } tuşuna basın.
tui-not-relayed = Makine çevrimdışı. İstek gönderilmedi.
tui-give-offline-uncertain = Makine çevrimdışı veya yanıtı kayıp. Görevi ve ajanı kontrol edin.
tui-batch-uncertain = Kayıt doğrulanamadı. Görev listesini yenileyin.
tui-give-uncertain = Görevin verildiği doğrulanamadı. Görevi ve ajanı kontrol edin.
tui-board-uncertain = Sonuç doğrulanamadı. Görev listesini yenileyip kontrol edin.
tui-config-uncertain = Değişiklik doğrulanamadı. Ajan ayarlarını kontrol edin.
tui-prompt-uncertain = Mesaj ulaşmış olabilir. Tekrar göndermeden önce konuşmayı kontrol edin.
tui-turn-uncertain = Tur durmuş olabilir. Konuşmayı kontrol edin.
tui-stop-uncertain = Ajan durmuş olabilir. Ajan listesini kontrol edin.
tui-forget-uncertain = Ajan kaldırılmış olabilir. Ajan listesini kontrol edin.
tui-answer-uncertain = Yanıtınız ulaşmış olabilir. Tekrar yanıtlamadan önce isteği kontrol edin.
tui-flow-stop-uncertain = Akış durmuş olabilir. Görev listesini yenileyip kontrol edin.
tui-run-stop-uncertain = Bu görevin akışı durmuş olabilir. Görev listesini yenileyip kontrol edin.

tui-request-left-seconds = { $n } sn kaldı
tui-request-left-minutes = { $n } dk kaldı
tui-request-left-hours = { $n } sa kaldı
tui-view-paused = Görüntü duraklatıldı
