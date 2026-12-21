import Foundation
import CryptoKit

final class Memory:Vault {
    var accounts=[Account]()
    func load() throws -> [Account]{accounts}
    func save(_ value:[Account]) throws{accounts=value}
}
@main struct Tests{
    static func main() async throws{
        signal(SIGPIPE,SIG_IGN)
        let vault=Memory()
        let clients=["google":"google-test","outlook":"microsoft-test"]
        var provider=Provider.google
        var authFields=[String:String]()
        var expired=false
        var reject=false
        var subject="test-a"
        var refreshCount=0
        let transport:Transport={req in
            let url=req.url!.absoluteString
            if url==provider.token{
                precondition(req.httpMethod=="POST")
                let fields=URLComponents(string:"?"+String(decoding:req.httpBody!,as:UTF8.self))!.queryItems!
                let body=Dictionary(uniqueKeysWithValues:fields.map{($0.name,$0.value!)})
                if body["grant_type"]=="refresh_token"{
                    refreshCount+=1
                    if reject{throw Issue.reconnect}
                    return ["access_token":"rotated-access","refresh_token":"rotated-refresh","expires_in":3600.0]
                }
                precondition(body["code"]=="test-code" && body["redirect_uri"]==authFields["redirect_uri"])
                precondition(base64url(Data(SHA256.hash(data:Data(body["code_verifier"]!.utf8))))==authFields["code_challenge"])
                return ["access_token":"fake-access","refresh_token":"fake-refresh","expires_in":expired ? 1.0:3600.0]
            }
            precondition(req.httpMethod=="GET" && req.value(forHTTPHeaderField:"Authorization")!.hasPrefix("Bearer "))
            if url==provider.profile{return ["id":subject,"sub":subject,"email":subject+"@example.org"]}
            let selected=Provider.allCases.first{url.hasPrefix($0.events+"?")}!
            let date=ISO8601DateFormatter().string(from:Date().addingTimeInterval(5000))
            let row:JSON=["summary":"Demo","subject":"Demo","start":["dateTime":date],"private":"do-not-return"]
            return [selected == .google ? "items":"value":[row,["isCancelled":true,"status":"cancelled"]]]
        }
        let fakeBrowse:(URL,Callback) async throws -> String={url,cb in
            precondition(url.absoluteString.hasPrefix(provider.authorize+"?"))
            authFields=Dictionary(uniqueKeysWithValues:URLComponents(url:url,resolvingAgainstBaseURL:false)!.queryItems!.map{($0.name,$0.value!)})
            precondition(authFields["code_challenge_method"]=="S256" && authFields["scope"]==provider.scope)
            precondition(!url.absoluteString.contains(cb.verifier))
            let state=authFields["state"]!
            func header(_ query:String)->String{"GET /?"+query+" HTTP/1.1\r\nHost: "+cb.authority+"\r\n\r\n"}
            precondition(cb.parse(header("state=wrong&code=test"))==nil)
            precondition(cb.parse(header("state="+state+"&state=x&code=test"))==nil)
            precondition(cb.parse(header("state="+state+"&code=123").replacingOccurrences(of:cb.authority,with:"other.invalid"))==nil)
            guard case .failure(.denied)=cb.parse(header("state="+state+"&error=access_denied")) else{fatalError()}
            async let code=Task.detached { try cb.wait(seconds:5) }.value
            let (_,response)=try await URLSession.shared.data(from:URL(string:cb.redirect+"?state="+state+"&code=test-code")!)
            precondition((response as? HTTPURLResponse)?.statusCode==200)
            return try await code
        }
        let app=WebCalendar(clients:clients,vault:vault,request:transport,browse:fakeBrowse)
        let first=try await app.run("connect",provider:.google)
        precondition((first["rows"] as! [JSON]).count==1)
        let firstID=vault.accounts[0].id
        subject="different"
        do{_=try await app.run("connect",provider:.google,id:firstID);fatalError()}catch Issue.mismatch{}
        precondition(vault.accounts.count==1)
        provider = .outlook
        expired=true
        let both=try await app.run("connect",provider:.outlook)
        precondition((both["rows"] as! [JSON]).count==2 && vault.accounts.count==2)
        precondition(vault.accounts[1].refresh=="rotated-refresh" && refreshCount==1)
        let encoded=String(decoding:try JSONSerialization.data(withJSONObject:both),as:UTF8.self)
        for secret in ["fake-access","fake-refresh","rotated-access","rotated-refresh","do-not-return"]{precondition(!encoded.contains(secret))}
        reject=true
        vault.accounts[1].expires=0
        let partial=try await app.run("sync")
        precondition((partial["rows"] as! [JSON]).count==1)
        precondition((partial["errors"] as! [String:String])[vault.accounts[1].id]=="reconnect")
        _=try await app.run("disconnect",id:vault.accounts[1].id)
        precondition(vault.accounts.count==1)
        _=try await app.run("disconnect",id:firstID)
        precondition(vault.accounts.isEmpty)
        let empty=WebCalendar(clients:[:],vault:vault,request:transport,browse:fakeBrowse)
        do{_=try await empty.run("connect",provider:.google);fatalError()}catch Issue.setup{}
        let callback=try Callback(.google)
        do{_=try callback.wait(seconds:0);fatalError()}catch Issue.timeout{}
        print("OK · OAuth · PKCE, loopback, state, denial, timeout, identity, refresh, multiple accounts, disconnect, redaction")
    }
}
