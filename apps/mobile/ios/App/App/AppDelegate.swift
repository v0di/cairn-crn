import UIKit
import AVFoundation
import Capacitor
import Security
import UniformTypeIdentifiers

@main
class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool { true }
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let config=UISceneConfiguration(name:"Default Configuration",sessionRole:session.role)
        config.delegateClass=SceneDelegate.self
        return config
    }
}

class WalletViewController: CAPBridgeViewController {
    override func capacitorDidLoad() { bridge?.registerPluginInstance(CairnWalletPlugin()) }
}

private enum WalletFailure: Error { case invalid(String) }
private func gatewayRoot(_ value:String) throws -> String {
    guard value.utf8.count<=2048,var components=URLComponents(string:value.trimmingCharacters(in:.whitespacesAndNewlines)),components.scheme?.lowercased()=="https",let host=components.host,!host.isEmpty,components.user==nil,components.password==nil,components.query==nil,components.fragment==nil,(components.path.isEmpty||components.path=="/"),(components.port==nil || (1...65535).contains(components.port!)) else { throw WalletFailure.invalid("Use an HTTPS gateway root URL without a path, credentials or query") }
    components.scheme="https";components.path=""
    guard let url=components.url else {throw WalletFailure.invalid("Invalid gateway URL")}
    return url.absoluteString
}
private func matches(_ value:String,_ pattern:String)->Bool { value.range(of:"^(?:"+pattern+")$",options:.regularExpression) != nil }

// One bounded ephemeral TLS transport per call. No cookie jar, redirect following,
// custom trust evaluation, persistence or unbounded URLSession completion buffer.
private final class GatewayTransport:NSObject,URLSessionDataDelegate {
    private var data=Data(),session:URLSession?,done=false
    private let completion:(Result<[String:Any],Error>)->Void
    private let guardLock=NSLock()
    init(_ completion:@escaping(Result<[String:Any],Error>)->Void){self.completion=completion}
    func start(endpoint:String,path:String,body:[String:Any]?,token:String?) throws {
        let root=try gatewayRoot(endpoint)
        guard let url=URL(string:root+path) else {throw WalletFailure.invalid("Invalid gateway URL")}
        var request=URLRequest(url:url);request.timeoutInterval=10
        request.setValue("application/json",forHTTPHeaderField:"Accept")
        if let token {request.setValue("Bearer "+token,forHTTPHeaderField:"Authorization")}
        if let body {let bytes=try JSONSerialization.data(withJSONObject:body,options:[.sortedKeys]);guard bytes.count<=70000 else{throw WalletFailure.invalid("Wallet request too large")};request.httpMethod="POST";request.httpBody=bytes;request.setValue("application/json",forHTTPHeaderField:"Content-Type")}
        let configuration=URLSessionConfiguration.ephemeral
        configuration.httpCookieStorage=nil;configuration.httpShouldSetCookies=false;configuration.urlCache=nil
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.timeoutIntervalForRequest=10;configuration.timeoutIntervalForResource=15
        configuration.tlsMinimumSupportedProtocolVersion = .TLSv13
        let queue=OperationQueue();queue.maxConcurrentOperationCount=1
        session=URLSession(configuration:configuration,delegate:self,delegateQueue:queue)
        session?.dataTask(with:request).resume()
    }
    private func finish(_ result:Result<[String:Any],Error>){guardLock.lock();if done{guardLock.unlock();return};done=true;guardLock.unlock();session?.invalidateAndCancel();session=nil;completion(result)}
    func urlSession(_ session:URLSession,task:URLSessionTask,willPerformHTTPRedirection response:HTTPURLResponse,newRequest request:URLRequest,completionHandler:@escaping(URLRequest?)->Void){completionHandler(nil);finish(.failure(WalletFailure.invalid("Gateway redirects are not allowed")))}
    func urlSession(_ session:URLSession,dataTask:URLSessionDataTask,didReceive response:URLResponse,completionHandler:@escaping(URLSession.ResponseDisposition)->Void){if response.expectedContentLength>2100000{completionHandler(.cancel);finish(.failure(WalletFailure.invalid("Gateway response too large")))}else{completionHandler(.allow)}}
    func urlSession(_ session:URLSession,dataTask:URLSessionDataTask,didReceive chunk:Data){if data.count+chunk.count>2100000{finish(.failure(WalletFailure.invalid("Gateway response too large")))}else{data.append(chunk)}}
    func urlSession(_ session:URLSession,task:URLSessionTask,didCompleteWithError error:Error?){
        if let error{finish(.failure(error));return}
        do{guard let response=task.response as? HTTPURLResponse,let object=try JSONSerialization.jsonObject(with:data) as? [String:Any] else{throw WalletFailure.invalid("Invalid gateway response")};guard (200...299).contains(response.statusCode),object["error"]==nil else{throw WalletFailure.invalid(object["error"] as? String ?? "Gateway request failed")};finish(.success(object))}catch{finish(.failure(error))}
    }
}

@objc(CairnWalletPlugin)
public class CairnWalletPlugin:CAPPlugin,CAPBridgedPlugin,UIDocumentPickerDelegate {
    public let identifier="CairnWalletPlugin"
    public let jsName="CairnWallet"
    public let pluginMethods:[CAPPluginMethod] = ["info","connect","rpc","disconnect","secure","copy","share","exportBackup","importBackup","scanQR"].map{CAPPluginMethod(name:$0,returnType:CAPPluginReturnPromise)}
    private let service="org.cairn.wallet.node-session-v1"
    private let allowed:Set<String>=["status","balance","utxos","history","transaction","submit-tx"]
    private let capacity=NSLock();private var active=0
    private var documentCall:CAPPluginCall?,exportURL:URL?
    private var cameraOpen=false
    @objc func scanQR(_ call:CAPPluginCall) {
        DispatchQueue.main.async {
            guard !self.cameraOpen, self.documentCall == nil, let host=self.bridge?.viewController, host.presentedViewController == nil else {call.reject("A camera or document picker is already open");return}
            self.cameraOpen=true
            let present={
                let scanner=CairnQRScanner(pairing:call.getString("purpose")=="pairing") { [weak self] value,error in
                    self?.cameraOpen=false
                    if let error {call.reject(error)}
                    else if let value {call.resolve(["ScanResult":value,"format":0])}
                    else {call.resolve(["cancelled":true])}
                }
                scanner.modalPresentationStyle = .fullScreen
                host.present(scanner,animated:true)
            }
            switch AVCaptureDevice.authorizationStatus(for:.video) {
            case .authorized: present()
            case .notDetermined:
                AVCaptureDevice.requestAccess(for:.video) {granted in DispatchQueue.main.async {if granted {present()} else {self.cameraOpen=false;call.reject("Camera permission denied. Enter the details manually.")}}}
            default: self.cameraOpen=false;call.reject("Camera permission denied. Enter the details manually.")
            }
        }
    }
    private func keyQuery()->[String:Any]{[kSecClass as String:kSecClassGenericPassword,kSecAttrService as String:service,kSecAttrAccount as String:"node"]}
    private func stored() throws -> [String:String]? {
        var query=keyQuery();query[kSecReturnData as String]=true;query[kSecMatchLimit as String]=kSecMatchLimitOne
        var result:CFTypeRef?;let status=SecItemCopyMatching(query as CFDictionary,&result)
        if status==errSecItemNotFound{return nil}
        guard status==errSecSuccess,let data=result as? Data,data.count<=8192,let object=try JSONSerialization.jsonObject(with:data) as? [String:String],let endpoint=object["endpoint"],let token=object["token"],matches(token,"[0-9a-f]{64}") else{throw WalletFailure.invalid("Unlock your device or reconnect your node")}
        _=try gatewayRoot(endpoint);return object
    }
    private func save(endpoint:String,token:String) throws {
        guard matches(token,"[0-9a-f]{64}") else{throw WalletFailure.invalid("Invalid gateway session")}
        let data=try JSONSerialization.data(withJSONObject:["endpoint":endpoint,"token":token])
        let updates:[String:Any]=[kSecValueData as String:data,kSecAttrAccessible as String:kSecAttrAccessibleWhenUnlockedThisDeviceOnly]
        var status=SecItemUpdate(keyQuery() as CFDictionary,updates as CFDictionary)
        if status==errSecItemNotFound{var query=keyQuery();updates.forEach{query[$0.key]=$0.value};status=SecItemAdd(query as CFDictionary,nil)}
        guard status==errSecSuccess else{throw WalletFailure.invalid("Secure session storage is unavailable; unlock your device and pair again")}
    }
    private func fail(_ call:CAPPluginCall,_ error:Error){DispatchQueue.main.async{if case WalletFailure.invalid(let text)=error{call.reject(text)}else{call.reject("Secure node operation failed. Check the connection, certificate and pairing.")}}}
    private func request(_ call:CAPPluginCall,endpoint:String,path:String,body:[String:Any]?,token:String?,done:@escaping([String:Any])throws->Void){
        capacity.lock();guard active<8 else{capacity.unlock();call.reject("Wallet is busy; try again shortly");return};active+=1;capacity.unlock()
        let transport=GatewayTransport{result in
            self.capacity.lock();self.active-=1;self.capacity.unlock()
            do{try done(result.get())}catch{self.fail(call,error)}
        }
        do{try transport.start(endpoint:endpoint,path:path,body:body,token:token)}catch{capacity.lock();active-=1;capacity.unlock();fail(call,error)}
    }
    @objc func info(_ call:CAPPluginCall){do{guard let value=try stored(),let endpoint=value["endpoint"],let token=value["token"] else{call.resolve(["authenticated":false]);return};request(call,endpoint:endpoint,path:"/api/session",body:nil,token:token){result in var info=result;info["endpoint"]=endpoint;call.resolve(info)}}catch{fail(call,error)}}
    @objc func connect(_ call:CAPPluginCall){do{let endpoint=try gatewayRoot(call.getString("endpoint") ?? "");guard let code=call.getString("code"),matches(code,"[0-9a-f]{32}") else{throw WalletFailure.invalid("Enter the 32-character pairing code")};request(call,endpoint:endpoint,path:"/api/native/connect",body:["code":code],token:nil){result in guard let token=result["token"] as? String,let network=result["network"] as? String else{throw WalletFailure.invalid("Invalid gateway session")};try self.save(endpoint:endpoint,token:token);call.resolve(["authenticated":true,"network":network])}}catch{fail(call,error)}}
    @objc func rpc(_ call:CAPPluginCall){do{guard let method=call.getString("method"),allowed.contains(method) else{throw WalletFailure.invalid("Unsupported wallet request")};guard let session=try stored(),let endpoint=session["endpoint"],let token=session["token"] else{throw WalletFailure.invalid("Connect your own HTTPS node gateway first")};request(call,endpoint:endpoint,path:"/api/rpc",body:["method":method,"params":call.getObject("params") ?? [:]],token:token){result in guard let object=result["result"] as? [String:Any] else{throw WalletFailure.invalid("Invalid node response")};call.resolve(object)}}catch{fail(call,error)}}
    @objc func disconnect(_ call:CAPPluginCall){do{let value=try stored();SecItemDelete(keyQuery() as CFDictionary);guard let endpoint=value?["endpoint"],let token=value?["token"] else{call.resolve(["disconnected":true]);return};request(call,endpoint:endpoint,path:"/api/disconnect",body:[:],token:token){_ in call.resolve(["disconnected":true])}}catch{SecItemDelete(keyQuery() as CFDictionary);fail(call,error)}}
    @objc func secure(_ call:CAPPluginCall){call.resolve(["privacyCover":true])}
    @objc func copy(_ call:CAPPluginCall){guard let value=call.getString("value"),matches(value,"[0-9a-f]{64}|(?:crn|tcrn|rcrn)1[0-9a-f]{72}") else{call.reject("Invalid public address or transaction ID");return};DispatchQueue.main.async{UIPasteboard.general.setItems([[UIPasteboard.typeAutomatic:value]],options:[.localOnly:true,.expirationDate:Date().addingTimeInterval(120)]);call.resolve()}}
    @objc func share(_ call:CAPPluginCall){guard let value=call.getString("value"),matches(value,"[0-9a-f]{64}|(?:crn|tcrn|rcrn)1[0-9a-f]{72}") else{call.reject("Invalid public address");return};DispatchQueue.main.async{let sheet=UIActivityViewController(activityItems:[value],applicationActivities:nil);if let popover=sheet.popoverPresentationController,let view=self.bridge?.viewController?.view{popover.sourceView=view;popover.sourceRect=CGRect(x:view.bounds.midX,y:view.bounds.midY,width:1,height:1)};self.bridge?.viewController?.present(sheet,animated:true);call.resolve()}}
    private func validateBackup(_ data:Data)throws {
        guard data.count<=4096,let value=try JSONSerialization.jsonObject(with:data) as? [String:Any],Set(value.keys)==Set(["format","network","kdf","salt","nonce","pub","ciphertext","tag"]),value["format"] as? Int==1,let network=value["network"] as? Int,(1...3).contains(network),let kdf=value["kdf"] as? [String:Any],Set(kdf.keys)==Set(["name","N","r","p"]),kdf["name"] as? String=="scrypt",kdf["N"] as? Int==32768,kdf["r"] as? Int==8,kdf["p"] as? Int==1 else{throw WalletFailure.invalid("Unsupported encrypted Cairn backup")}
        for(key,size)in[("salt",32),("nonce",24),("pub",64),("ciphertext",64),("tag",32)]{guard let text=value[key] as? String,matches(text,"[0-9a-f]{\(size)}") else{throw WalletFailure.invalid("Invalid encrypted backup")}}
    }
    @objc func exportBackup(_ call:CAPPluginCall){do{guard let text=call.getString("data"),let data=text.data(using:.utf8) else{throw WalletFailure.invalid("Invalid encrypted backup")};try validateBackup(data);DispatchQueue.main.async{guard self.documentCall==nil && !self.cameraOpen else{call.reject("A document picker is already open");return};do{let directory=FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString,isDirectory:true);try FileManager.default.createDirectory(at:directory,withIntermediateDirectories:true);let url=directory.appendingPathComponent("Cairn.wallet");try data.write(to:url,options:[.atomic,.completeFileProtection]);var excluded=url;var values=URLResourceValues();values.isExcludedFromBackup=true;try excluded.setResourceValues(values);self.exportURL=url;self.documentCall=call;let picker=UIDocumentPickerViewController(forExporting:[url],asCopy:true);picker.delegate=self;self.bridge?.viewController?.present(picker,animated:true)}catch{self.fail(call,error)}}}catch{fail(call,error)}}
    @objc func importBackup(_ call:CAPPluginCall){DispatchQueue.main.async{guard self.documentCall==nil && !self.cameraOpen else{call.reject("A document picker is already open");return};self.documentCall=call;let picker=UIDocumentPickerViewController(forOpeningContentTypes:[.data,.json],asCopy:true);picker.allowsMultipleSelection=false;picker.delegate=self;self.bridge?.viewController?.present(picker,animated:true)}}
    private func clearPicker(){documentCall=nil;if let url=exportURL{try? FileManager.default.removeItem(at:url.deletingLastPathComponent())};exportURL=nil}
    public func documentPickerWasCancelled(_ controller:UIDocumentPickerViewController){documentCall?.resolve(["cancelled":true,"saved":false]);clearPicker()}
    public func documentPicker(_ controller:UIDocumentPickerViewController,didPickDocumentsAt urls:[URL]){guard let call=documentCall else{return};defer{clearPicker()};if exportURL != nil{call.resolve(["saved":true]);return};guard let url=urls.first else{call.reject("Choose an encrypted wallet backup");return};let access=url.startAccessingSecurityScopedResource();defer{if access{url.stopAccessingSecurityScopedResource()}};do{guard let input=InputStream(url:url) else{throw WalletFailure.invalid("Unable to read backup")};input.open();defer{input.close()};var data=Data();var buffer=[UInt8](repeating:0,count:1024);while input.hasBytesAvailable{let count=input.read(&buffer,maxLength:buffer.count);if count<0{throw WalletFailure.invalid("Backup read failed")};if count==0{break};guard data.count+count<=4096 else{throw WalletFailure.invalid("Backup exceeds 4KB")};data.append(contentsOf:buffer.prefix(count))};try validateBackup(data);guard let text=String(data:data,encoding:.utf8) else{throw WalletFailure.invalid("Invalid backup encoding")};call.resolve(["data":text])}catch{fail(call,error)}}
}

// Uses only Apple's on-device QR metadata decoder. No frame/file/network export.
private final class CairnQRScanner:UIViewController,AVCaptureMetadataOutputObjectsDelegate {
    private let capture=AVCaptureSession()
    private let queue=DispatchQueue(label:"org.cairn.wallet.qr-camera")
    private let pairing:Bool
    private let completion:(String?,String?)->Void
    private var preview:AVCaptureVideoPreviewLayer?
    private var device:AVCaptureDevice?
    private var finished=false
    private var timeout:DispatchWorkItem?
    private var backgroundObserver:NSObjectProtocol?
    private let flash=UIButton(type:.system)
    init(pairing:Bool,completion:@escaping(String?,String?)->Void) {self.pairing=pairing;self.completion=completion;super.init(nibName:nil,bundle:nil)}
    required init?(coder:NSCoder) {fatalError("Use the explicit scanner initializer")}
    override func viewDidLoad() {
        super.viewDidLoad();view.backgroundColor = .black
        let layer=AVCaptureVideoPreviewLayer(session:capture);layer.videoGravity = .resizeAspectFill;view.layer.addSublayer(layer);preview=layer
        let heading=UILabel();heading.text="Scan a Cairn QR code";heading.font = .systemFont(ofSize:24,weight:.semibold);heading.textColor = .white
        let hint=UILabel();hint.text=pairing ? "Point at the pairing QR in your desktop Cairn wallet" : "Point at your recipient’s Cairn receiving QR";hint.font = .systemFont(ofSize:16);hint.textColor=UIColor(red:0.86,green:0.82,blue:0.98,alpha:1);hint.numberOfLines=0
        let top=UIStackView(arrangedSubviews:[heading,hint]);top.axis = .vertical;top.spacing=12;top.isLayoutMarginsRelativeArrangement=true;top.layoutMargins=UIEdgeInsets(top:20,left:24,bottom:20,right:24);top.backgroundColor=UIColor.black.withAlphaComponent(0.8);top.translatesAutoresizingMaskIntoConstraints=false;view.addSubview(top)
        let cancel=UIButton(type:.system);cancel.setTitle("Cancel",for:.normal);cancel.titleLabel?.font = .systemFont(ofSize:18,weight:.semibold);cancel.addTarget(self,action:#selector(cancelScan),for:.touchUpInside)
        flash.setTitle("Flashlight",for:.normal);flash.titleLabel?.font = .systemFont(ofSize:18,weight:.semibold);flash.isEnabled=false;flash.addTarget(self,action:#selector(toggleTorch),for:.touchUpInside)
        let bottom=UIStackView(arrangedSubviews:[cancel,flash]);bottom.axis = .horizontal;bottom.distribution = .fillEqually;bottom.backgroundColor=UIColor.black.withAlphaComponent(0.85);bottom.translatesAutoresizingMaskIntoConstraints=false;view.addSubview(bottom)
        NSLayoutConstraint.activate([top.leadingAnchor.constraint(equalTo:view.leadingAnchor),top.trailingAnchor.constraint(equalTo:view.trailingAnchor),top.topAnchor.constraint(equalTo:view.safeAreaLayoutGuide.topAnchor),bottom.leadingAnchor.constraint(equalTo:view.leadingAnchor),bottom.trailingAnchor.constraint(equalTo:view.trailingAnchor),bottom.bottomAnchor.constraint(equalTo:view.safeAreaLayoutGuide.bottomAnchor),bottom.heightAnchor.constraint(equalToConstant:72)])
        let expiry=DispatchWorkItem{[weak self] in self?.finish(nil,nil)};timeout=expiry;DispatchQueue.main.asyncAfter(deadline:.now()+120,execute:expiry)
        backgroundObserver=NotificationCenter.default.addObserver(forName:UIApplication.didEnterBackgroundNotification,object:nil,queue:.main){[weak self] _ in self?.finish(nil,nil)}
        queue.async { [weak self] in self?.configure() }
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews();preview?.frame=view.bounds
        let angle:CGFloat
        switch view.window?.windowScene?.interfaceOrientation {
        case .landscapeLeft:angle=0
        case .landscapeRight:angle=180
        case .portraitUpsideDown:angle=270
        default:angle=90
        }
        if let connection=preview?.connection,connection.isVideoRotationAngleSupported(angle){connection.videoRotationAngle=angle}
    }
    private func configure() {
        guard let camera=AVCaptureDevice.default(.builtInWideAngleCamera,for:.video,position:.back) ?? AVCaptureDevice.default(for:.video) else {DispatchQueue.main.async{self.finish(nil,"Camera unavailable. Enter the details manually.")};return}
        do {
            let input=try AVCaptureDeviceInput(device:camera)
            capture.beginConfiguration()
            if capture.canSetSessionPreset(.hd1280x720){capture.sessionPreset = .hd1280x720}
            guard capture.canAddInput(input) else {capture.commitConfiguration();throw WalletFailure.invalid("Camera unavailable")}
            capture.addInput(input)
            let output=AVCaptureMetadataOutput()
            guard capture.canAddOutput(output) else {capture.commitConfiguration();throw WalletFailure.invalid("QR capture unavailable")}
            capture.addOutput(output);output.setMetadataObjectsDelegate(self,queue:.main)
            guard output.availableMetadataObjectTypes.contains(.qr) else {capture.commitConfiguration();throw WalletFailure.invalid("QR capture unavailable")}
            output.metadataObjectTypes=[.qr];capture.commitConfiguration();device=camera
            DispatchQueue.main.async{self.flash.isEnabled=camera.hasTorch}
            capture.startRunning()
        } catch {DispatchQueue.main.async{self.finish(nil,"Camera unavailable. Enter the details manually.")}}
    }
    @objc private func cancelScan(){finish(nil,nil)}
    @objc private func toggleTorch(){queue.async{guard let camera=self.device,camera.hasTorch else{return};do{try camera.lockForConfiguration();let enabled=camera.torchMode != .on;camera.torchMode=enabled ? .on : .off;camera.unlockForConfiguration();DispatchQueue.main.async{self.flash.setTitle(enabled ? "Flashlight off" : "Flashlight",for:.normal)}}catch{}}}
    func metadataOutput(_ output:AVCaptureMetadataOutput,didOutput objects:[AVMetadataObject],from connection:AVCaptureConnection) {
        guard !finished,let code=objects.first as? AVMetadataMachineReadableCodeObject,code.type == .qr,let value=code.stringValue else{return}
        guard value.utf8.count<=4096,value.utf16.count<=1024 else{finish(nil,"QR data is too large");return}
        finish(value,nil)
    }
    private func finish(_ value:String?,_ error:String?) {
        guard !finished else{return};finished=true;timeout?.cancel()
        queue.async{if self.capture.isRunning{self.capture.stopRunning()}}
        if presentingViewController != nil {dismiss(animated:true){self.completion(value,error)}}else{completion(value,error)}
    }
    override func viewDidDisappear(_ animated:Bool){super.viewDidDisappear(animated);if !finished{finish(nil,nil)}}
    deinit {timeout?.cancel();if let backgroundObserver{NotificationCenter.default.removeObserver(backgroundObserver)}}
}
