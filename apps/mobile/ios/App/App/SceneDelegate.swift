import UIKit
import Capacitor

class SceneDelegate:UIResponder,UIWindowSceneDelegate {
    var window:UIWindow?
    private var privacyCover:UIView?
    func scene(_ scene:UIScene,willConnectTo session:UISceneSession,options:UIScene.ConnectionOptions){
        guard let windowScene=scene as? UIWindowScene else{return}
        window=UIWindow(windowScene:windowScene);window?.rootViewController=WalletViewController();window?.makeKeyAndVisible()
        SceneDelegateProxy.shared.scene(scene,willConnectTo:session,options:options)
    }
    func sceneWillResignActive(_ scene:UIScene){
        if let controller=window?.rootViewController as? CAPBridgeViewController{controller.webView?.evaluateJavaScript("window.dispatchEvent(new Event('cairn-native-lock'));",completionHandler:nil)}
        guard privacyCover==nil,let window else{return};let cover=UILabel(frame:window.bounds);cover.backgroundColor=UIColor(red:0.97,green:0.97,blue:0.99,alpha:1);cover.textColor=UIColor(red:0.47,green:0.33,blue:0.87,alpha:1);cover.textAlignment = .center;cover.numberOfLines=2;cover.font = .systemFont(ofSize:22,weight:.semibold);cover.text="Cairn Wallet\nYour wallet is locked";window.addSubview(cover);privacyCover=cover
    }
    func sceneDidBecomeActive(_ scene:UIScene){privacyCover?.removeFromSuperview();privacyCover=nil}
}
