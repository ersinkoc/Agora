# Genel ad kartının sözleri (ADR-0067 Amendment B, t-15510). Kartla birlikte yüklenir; kart yalnızca Agora'nızı çalıştıran makine bu
# değişikliği pencereden aldığında açılır, böylece giriş ekranı bu sözleri taşımaz (docs/design/performance.md).
reach-proxy-hint = Agora'nızın önündeki bir ara sunucunun (vekil), örneğin bir tünelin, tek bir genel ada yanıt vermesini sağlayın. Değişikliği bu cihaz imzalar ve değişiklik Agora'nızı çalıştıran makinede yapılır.
reach-proxy-cli-only = Agora'nızın önündeki bir ara sunucunun (vekil) bir genel ada yanıt vermesi için Agora'nızı çalıştıran makinede `agora remote proxy --trust-header BAŞLIK --host AD` komutunu çalıştırın; `agora remote off` onu kapatır. Bu komut Agora'nın ayarladığı tailnet adlarını da kaldırır ve Agora'nın Tailscale Serve kuralını kapatabilir; önce diğer erişim yollarınızı kontrol edin.
reach-proxy-host = Genel ad
reach-proxy-header = Ziyaretçinin adresini taşıyan başlık
reach-proxy-tunnel = cloudflared için satırlar
reach-proxy-tunnel-hint = Vekil bir Cloudflare Tunnel ise bu satırları, Agora'nızı çalıştıran makinede `cloudflared` ayarlarına, kendi tünel ve kimlik satırlarının altına koyun. Cloudflare'ın eklediği başlık `CF-Connecting-IP` başlığıdır. Önce Cloudflare'da bu ad için bir oturum açma koyun (Cloudflare Access).
reach-proxy-warning = Bu adı bilen herkes, vekil önce kendi girişini istemedikçe Agora'nızın giriş sayfasına ulaşabilir. İçeri girmek için ekran parolanız yine gerekir.
reach-proxy-ack = Anlıyorum
reach-proxy-turn-on = Bu ada yanıt ver
reach-proxy-turn-off = { $host } adına yanıt vermeyi bırak
reach-proxy-done-on = Agora'nız artık { $host } adına yanıt veriyor.
reach-proxy-done-off = Agora'nız artık hiçbir genel ada yanıt vermiyor.
reach-proxy-set = O makinede zaten bir vekil ayarlı, bu yüzden hiçbir şey değiştirilmedi. Bu kart ayarları yeniden okuyor.
reach-proxy-cli = Bu vekil o makinede pencerenin değiştiremeyeceği biçimde ayarlandı (birden çok ad, bir vekil adresi ya da okunamayan bir ayar dosyası); onu orada `agora remote off` ile değiştirin. Bu komut Agora'nın ayarladığı tailnet adlarını da kaldırır ve Agora'nın Tailscale Serve kuralını kapatabilir; önce diğer erişim yollarınızı kontrol edin.
reach-proxy-err-host = "{ $host }" bir genel ad değil. agora.example.com gibi, https:// ve bağlantı noktası olmadan bir ad kullanın.
reach-proxy-err-header = "{ $header }" ziyaretçinin adresini taşıyamaz. Vekilin her zaman kendisinin koyduğu, sade bir başlık adı kullanın.
reach-proxy-err-password = Önce bir ekran parolası belirleyin. Parola olmadan hiçbir genel ada yanıt verilmez.
reach-proxy-err-changed = O makinedeki vekil ayarları bu istekle eşleşmiyor ya da okunamıyor, bu yüzden hiçbir şey değiştirilmedi. Ayarları Agora'nızı çalıştıran makinede kontrol edin.
reach-proxy-err-busy = Vekile yapılan başka bir değişiklik zamanında bitmedi. Hiçbir şey değiştirilmedi; yeni bir değişikliği imzalamak için yeniden basın.
reach-proxy-err-unsaved = O makine değişikliği kendi kaydına yazamadı, bu yüzden hiçbir şey değiştirilmedi.
reach-proxy-lost = Yanıt gelmedi, bu yüzden genel ad değişmiş olabilir. Bu kart yeniden okunuyor; yeniden basmadan önce oraya bakın.
