# Ekip olarak çalışma

Agora’nıza başka birini davet edebilirsiniz. Davet ettiğiniz kişi kendi tarayıcısıyla oturum açar ve yalnızca kendisine verdiğiniz projeleri görür. Yetkisi varsa bu projelerde ajan başlatabilir. Sahip siz olmayı sürdürürsünüz. Kişileri ve projeleri yönetir, kimin hangi işlemi yaptığını gösteren denetim kayıtları dahil her şeyi görürsünüz. Aşağıdaki komutları **hub’ın çalıştığı makinedeki** (ilk kurduğunuz bilgisayardaki) terminalde çalıştırın. Diğer kişinin yalnızca Agora’nıza erişebilen bir tarayıcıya ihtiyacı vardır. Bunun için aynı ağı, Tailscale’i veya [uzaktan erişimi](remote-hub.md) kullanabilir.

Üç rol vardır. **Sahip** olarak tüm yetkiler sizdedir. **Üye** kendisine verilen projelerde ajan başlatıp durdurabilir, ajanlara yazabilir, görebildiği ajanlara görev verebilir ve kendi tarayıcısının imzaladığı işlemleri onaylayabilir. **İzleyici** projeleri ve panolarını okuyabilir. Sahip, paylaşılan panoya doğrudan kart ekleyebilir, ayarlarını değiştirebilir ve raporları kabul edebilir.

Bu rehber kullanıcı rolleriyle ilgilidir. Lider, geliştirici ve inceleyici gibi ajan rolleri için **Projeler** bölümünü açıp projeyi seçin ve **Ekip** sekmesine gidin veya `agora manual team` komutunu çalıştırın.

## 1. Kişiyi ekleyin

`Ayla` yerine davet edeceğiniz kişinin adını yazın. Salt okunur erişim için `--role viewer` kullanın ve 4. adımı atlayın.

```
agora hub user add Ayla --role member
```

Örnek çıktı aşağıdaki gibidir.

```
Added ayla as member. Their sign-in code: EFY2-J57V (valid for 10 minutes). …
```

`Added` sözcüğünden sonraki kimliği kopyalayın. Aşağıdaki örneklerde `ayla` yerine bu kimliği kullanın. `agora hub user list` ekip üyelerini ve projelerini gösterir.

## 2. Kişiye bir proje atayın

`agora hub user projects` komutu, makinelerinizin bildirdiği projeleri `MACHINE/PROJECT` biçiminde, klasörleriyle birlikte listeler.

```
blackview/demo-app    /home/you/code/demo-app
```

Aşağıdaki `blackview/demo-app` yerine paylaşmak istediğiniz klasörün satırındaki ilk sütunu kullanın. Liste boşsa sahip olarak o klasörde [bir ajan başlatın](add-an-agent.md) ve listeleme komutunu yeniden çalıştırın.

```
agora hub user grant ayla blackview/demo-app
```

`agora hub user list` çıktısında `works in blackview/demo-app` ifadesini arayın. Komut değişikliğin hazır yedeğe ulaşıp ulaşmadığını da bildirebilir. Erişimi geri almak için `grant` yerine `revoke` kullanın. Kullanıcının projenin bir kopyasıyla çalışacağı her makinede ayrı ayrı yetki verin. Makine ve proje adlarını `agora hub user projects` çıktısından alın.

## 3. Oturum açmasına izin verin

Güvendiğiniz bir iletişim kanalıyla kişiye Agora’nızın adresini ve oturum açma kodunu gönderin. Hub makinesinin ağınızdaki adresini ve bağlantı noktasını kullanın. Örneğin `https://192.168.2.111:7443/` uygun bir adrestir. `localhost` kullanmayın. Bu adres diğer kişinin kendi bilgisayarını gösterir. Hub’ın ağdan bağlantı kabul etmesi gerekir. [Makine ekleme](add-a-machine.md) rehberinin 1. adımına bakın. Kişi ağınızın dışındaysa [uzaktan erişim](remote-hub.md) rehberini okuyun.

1. Kişiden adresi kendi tarayıcısında açmasını isteyin. Sertifika uyarısı çıkarsa devam etmeden önce sertifika yetkilisinin SHA-256 parmak izini hub makinesindeki `agora hub fingerprint` çıktısıyla karşılaştırın.
2. **Kod** alanına kişinin davet kodunu girin. Onay isteği zaten açıksa **Bunun yerine kod kullan** seçeneğine basın. **Sahibinden bu tarayıcıyı onaylamasını iste** seçeneği tarayıcıda sahip hesabıyla oturum açar. Bu seçeneği yalnızca sahibin kendi cihazlarında kullanın.
3. İstenirse **Ekran parolası** alanını doldurun ve **Oturum aç** düğmesine basın.

Kod tek kullanımlıktır ve 10 dakika geçerlidir. Yeni kod üretmek için `agora hub user login ayla` çalıştırın.

Kişinin penceresinde yalnızca verdiğiniz projeler ve bunlarla ilişkili makineler görünür. Paylaşılan panoyu okumak için **Projeler** bölümünde projeyi seçip **Görevler** sekmesine gidin. Projenin makinelerinden en az birinde erişim izni bulunan üye veya izleyici paylaşılan panoyu okuyabilir. Üye, izni kapsamındaki makinelerde çalışan ajanlara görev verebilir. İzleyici kart ve raporları okuyabilir.

## 4. Makinede kişinin tarayıcısına güvenin

Makine, bu kişi adına ajan başlatmadan önce sizin tarayıcınıza olduğu gibi onun tarayıcısına da güvenmelidir. [Ajan başlatma](add-an-agent.md) rehberinin 2. adımına bakın. Kişi bir klasör seçtiğinde pencere, tarayıcısının parmak izini makine sahibiyle paylaşmasını ister. O makinedeki cihazları listeleyin.

```
agora node trust --from-hub
```

**Diğer kişilerin cihazları** listesini bulun. Tarayıcının yanındaki kullanıcı kimliğini kontrol edin.

```
Chrome · Linux (web-b0f8493fef61aaee) · of ayla · registered 2026-12-03 16:58 UTC
fingerprint 777f-5056-43aa-0a31-83fe-785b
```

Kendi cihazlarınıza güvenip güvenmeyeceğiniz sorulursa `n` yanıtını verin. Kişiden **Ayarlar → Cihazlar ve güven** altında görünen parmak izini size okumasını isteyin. Eşleşiyorsa aşağıdaki örnekteki parmak izi yerine onun parmak izini yazın. Kişinin ajan başlatacağı her makinede bu adımı tekrarlayın.

```
agora node trust --from-hub --include-others --yes --fingerprint 777f-5056-43aa-0a31-83fe-785b
```

`Trusted Chrome · Linux (web-b0f8493fef61aaee, 777f-5056-43aa-0a31-83fe-785b) on this machine.` mesajını görürsünüz. Kişi klasörü yeniden seçtiğinde artık verdiğiniz projede ajan başlatabilir.

## Kimin ne yaptığını görme

`agora hub audit verify` yazıldıktan sonra hiçbir denetim satırının değiştirilmediğini, silinmediğini veya araya eklenmediğini kontrol eder ve son halkayı (`SEQ:HEX`) yazdırır. Bu satırı saklayın. Daha sonra `agora hub audit verify SEQ:HEX` komutuyla o noktadan önceki kayıtların yeniden yazılıp yazılmadığını denetleyebilirsiniz. Zincir sağlamsa çıkış kodu 0, bozuksa 1’dir ve bozulmanın yeri belirtilir. Geçersiz `SEQ:HEX` veya hatalı argümanlar için 2, hub veritabanı okunamadığında 3 döner. Güncelleme sırasında eski bir Agora sürümünün yazdığı satırlar da 1 koduna yol açar ve kimlikleri gösterilir. `--allow-unlinked` seçeneği, hub bir sonraki açılışta bu satırları zincire bağlayana kadar onları kabul eder.

`agora hub audit export` tüm komutları, onayları, oturum açma işlemlerini ve rol değişikliklerini satır başına bir JSON nesnesi olarak yazar. Her satırda `who`, `action`, `node` ve sonuç bulunur. `--who ayla` yalnızca belirli bir kişinin kayıtlarını, `--since MS` ise belirli bir zamandan sonrakileri gösterir.

## Bir kişinin erişimini değiştirme veya sonlandırma

- Rolünü değiştirmek için `agora hub user role ayla viewer` çalıştırın.
- Bir projeye erişimini geri almak için `agora hub user revoke ayla blackview/demo-app` çalıştırın.
- Kişiyi kaldırmak için `agora hub user remove ayla` çalıştırın. Tarayıcısına güvenen her makinede `agora node untrust DEVICE_ID` komutuyla bu güveni de kaldırın. Kimlik yukarıdaki listede bulunan `web-...` değeridir.

## Sorun giderme

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| `More than one project fits demo-app. Choose one by its machine and folder ...` | Aynı adda birden çok proje vardır. Önerildiği gibi makine ve klasörü belirtin. Örnek komut `agora hub user grant ayla blackview /home/you/code/demo-app`. |
| `… has no project called … on blackview.` | Makine ve proje adını `agora hub user projects` çıktısından kopyalayın (2. adım). |
| Kişi “Rolünüz bu klasörü seçmenize izin vermiyor. Sahibine sorun.” mesajını görüyor | Klasör, kişiye verdiğiniz bir projede değil. Yetki verin (2. adım) veya doğru klasörü seçtiğinden emin olun. |
| Kod çalışmıyor | Kod kullanılmış veya üzerinden 10 dakikadan fazla zaman geçmiş olabilir. `agora hub user login ayla` ile yeni kod alın. |
| `Nothing was trusted` mesajıyla birlikte `--include-others` isteniyor | Parmak izlerini karşılaştırın ve 4. adımdaki komutu kullanın. |
