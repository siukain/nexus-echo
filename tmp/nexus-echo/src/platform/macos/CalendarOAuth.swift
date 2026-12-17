import AppKit
import CryptoKit
import Security
import Darwin

typealias JSON = [String: Any]
enum Issue: String, Error { case setup, browser, cancelled, timeout, denied, reconnect, network, storage, mismatch, invalid, limit }
enum Provider: String, Codable, CaseIterable {
    case google, outlook
    var authorize: String {
        self == .google ? "https://accounts.google.com/o/oauth2/v2/auth" :
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
    }
    var token: String {
        self == .google ? "https://oauth2.googleapis.com/token" :
            "https://login.microsoftonline.com/common/oauth2/v2.0/token"
    }
    var scope: String {
        self == .google ? "openid email https://www.googleapis.com/auth/calendar.events.readonly" :
            "offline_access https://graph.microsoft.com/User.Read https://graph.microsoft.com/Calendars.ReadBasic"
    }
    var profile: String {
        self == .google ? "https://openidconnect.googleapis.com/v1/userinfo" :
            "https://graph.microsoft.com/v1.0/me?$select=id,mail,userPrincipalName"
    }
    var events: String {
        self == .google ? "https://www.googleapis.com/calendar/v3/calendars/primary/events" :
            "https://graph.microsoft.com/v1.0/me/calendarView"
    }
    var host: String { self == .google ? "127.0.0.1" : "localhost" }
}

func digest(_ s: String) -> String {
    SHA256.hash(data: Data(s.utf8)).map { String(format:"%02x",$0) }.joined()
}
func base64url(_ d: Data) -> String {
    d.base64EncodedString().replacingOccurrences(of:"+",with:"-")
        .replacingOccurrences(of:"/",with:"_").replacingOccurrences(of:"=",with:"")
}
func randomString() throws -> String {
    var bytes=[UInt8](repeating:0,count:32)
    guard SecRandomCopyBytes(kSecRandomDefault,bytes.count,&bytes)==errSecSuccess else { throw Issue.invalid }
    return base64url(Data(bytes))
}
func encode(_ params:[String:String]) -> String {
    let safe=CharacterSet(charactersIn:"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
    return params.map { key,value in key+"="+(value.addingPercentEncoding(withAllowedCharacters:safe) ?? "") }.joined(separator:"&")
}

// A fresh listener accepts exactly the browser callback for this login attempt.
final class Callback {
    let fd:Int32
    let authority:String
    let state:String
    let verifier:String
    var redirect:String { "http://"+authority+"/" }
    init(_ provider:Provider) throws {
        state=try randomString()
        verifier=try randomString()
        let sock=socket(AF_INET,SOCK_STREAM,0)
        guard sock>=0 else {throw Issue.network}
        var addr=sockaddr_in()
        addr.sin_len=UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family=sa_family_t(AF_INET)
        addr.sin_addr.s_addr=inet_addr("127.0.0.1")
        var len=socklen_t(MemoryLayout<sockaddr_in>.size)
        let ok=withUnsafeMutablePointer(to:&addr) { ptr in
            ptr.withMemoryRebound(to:sockaddr.self,capacity:1) { p in
                bind(sock,p,len)==0 && listen(sock,4)==0 && getsockname(sock,p,&len)==0
            }
        }
        guard ok else { close(sock); throw Issue.network }
        fd=sock
        authority=provider.host+":"+String(UInt16(bigEndian:addr.sin_port))
    }
    deinit { close(fd) }
    func loginURL(_ provider:Provider,_ client:String) throws -> URL {
        var params=["client_id":client,"redirect_uri":redirect,"scope":provider.scope,"response_type":"code",
                    "state":state,"code_challenge_method":"S256",
                    "code_challenge":base64url(Data(SHA256.hash(data:Data(verifier.utf8)))),"prompt":"select_account"]
        if provider == .google {params["access_type"]="offline"; params["prompt"]="consent select_account"}
        guard let url=URL(string:provider.authorize+"?"+encode(params)) else {throw Issue.invalid}
        return url
    }
    func parse(_ header:String) -> Result<String,Issue>? {
        let lines=header.components(separatedBy:"\r\n")
        let hosts=lines.filter{$0.lowercased().hasPrefix("host:")}
        guard hosts.count==1,hosts[0].dropFirst(5).trimmingCharacters(in:.whitespaces).lowercased()==authority,
              let line=lines.first else {return nil}
        let parts=line.split(separator:" ")
        guard parts.count==3, parts[0]=="GET", parts[1].hasPrefix("/?"),
              let items=URLComponents(string:String(parts[1]))?.queryItems else {return nil}
        func single(_ name:String)->String? {
            let matches=items.filter{$0.name==name}
            return matches.count==1 ? matches[0].value : nil
        }
        guard single("state")==state else {return nil}
        if items.contains(where:{$0.name=="error"}){ return .failure(.denied) }
        guard let code=single("code"),!code.isEmpty else {return nil}
        return .success(code)
    }
    func wait(seconds:Double=180,watchParent:Bool=false) throws ->String {
        let deadline=ProcessInfo.processInfo.systemUptime+seconds
        while ProcessInfo.processInfo.systemUptime<deadline {
            if watchParent {
                var cancelled=pollfd(fd:STDIN_FILENO,events:Int16(POLLIN),revents:0)
                if poll(&cancelled,1,0)>0 { throw Issue.cancelled }
            }
            var polled=pollfd(fd:fd,events:Int16(POLLIN),revents:0)
            guard poll(&polled,1,250)>0 else {continue}
            let c=accept(fd,nil,nil)
            if c<0 {continue}
            defer {close(c)}
            var timeout=timeval(tv_sec:2,tv_usec:0)
            setsockopt(c,SOL_SOCKET,SO_RCVTIMEO,&timeout,socklen_t(MemoryLayout<timeval>.size))
            var buf=[UInt8](repeating:0,count:4096)
            var input=""
            let limit=min(deadline,ProcessInfo.processInfo.systemUptime+3)
            while !input.contains("\r\n\r\n") && input.utf8.count<16384 && ProcessInfo.processInfo.systemUptime<limit {
                let n=recv(c,&buf,buf.count,0)
                if n<=0 {break}
                input+=String(decoding:buf.prefix(n),as:UTF8.self)
            }
            let result=input.contains("\r\n\r\n") ? parse(input) : nil
            let status=result==nil ? "400 Bad Request":"200 OK"
            let body=result==nil ? "Solicitud no reconocida." : "Vuelve a Nexus Echo para comprobar el resultado. Puedes cerrar esta ventana."
            let response="HTTP/1.1 \(status)\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n"+body
            _=response.withCString{send(c,$0,response.utf8.count,0)}
            if let result {return try result.get()}
        }
        throw Issue.timeout
    }
}

struct Account:Codable {
    let id:String
    let provider:Provider
    let client:String
    let email:String
    var refresh:String
    var access:String
    var expires:TimeInterval
    var display:JSON {["id":id,"provider":provider.rawValue,"email":email]}
}
protocol Vault {
    func load() throws -> [Account]
    func save(_ accounts:[Account]) throws
}
struct Keychain:Vault {
    let profile:String
    var query:[String:Any] {
        [kSecClass as String:kSecClassGenericPassword,
         kSecAttrService as String:"local.nexusecho.calendar.oauth.v1",
         kSecAttrAccount as String:digest(profile)]
    }
    func load() throws -> [Account] {
        var q=query
        q[kSecReturnData as String]=true
        q[kSecMatchLimit as String]=kSecMatchLimitOne
        var value:CFTypeRef?
        let rc=SecItemCopyMatching(q as CFDictionary,&value)
        if rc==errSecItemNotFound{return []}
        guard rc==errSecSuccess,let data=value as? Data,
              let accounts=try? JSONDecoder().decode([Account].self,from:data) else {throw Issue.storage}
        return accounts
    }
    func save(_ accounts:[Account]) throws {
        var q=query
        if accounts.isEmpty {
            let rc=SecItemDelete(q as CFDictionary)
            guard rc==errSecSuccess || rc==errSecItemNotFound else {throw Issue.storage}
            return
        }
        let data=try JSONEncoder().encode(accounts)
        let change=[kSecValueData as String:data]
        var rc=SecItemUpdate(q as CFDictionary,change as CFDictionary)
        if rc==errSecItemNotFound {
            q[kSecValueData as String]=data
            q[kSecAttrLabel as String]="Nexus Echo · Calendarios"
            rc=SecItemAdd(q as CFDictionary,nil)
        }
        guard rc==errSecSuccess else {throw Issue.storage}
    }
}
final class NoRedirect:NSObject,URLSessionTaskDelegate {
    func urlSession(_ session:URLSession,task:URLSessionTask,willPerformHTTPRedirection response:HTTPURLResponse,
                    newRequest request:URLRequest,completionHandler:@escaping(URLRequest?)->Void){completionHandler(nil)}
}
func fetch(_ request:URLRequest) async throws ->JSON {
    let config=URLSessionConfiguration.ephemeral
    config.httpShouldSetCookies=false
    config.urlCache=nil
    config.timeoutIntervalForResource=18
    let session=URLSession(configuration:config,delegate:NoRedirect(),delegateQueue:nil)
    defer {session.invalidateAndCancel()}
    let (data,reply)=try await session.data(for:request)
    let code=(reply as? HTTPURLResponse)?.statusCode ?? 0
    let value=(try? JSONSerialization.jsonObject(with:data)) as? JSON
    if code==401 || value?["error"] as? String=="invalid_grant" {throw Issue.reconnect}
    if code==403{throw Issue.denied}
    if code==429{throw Issue.limit}
    if value?["error"] as? String=="invalid_client" {throw Issue.setup}
    guard code==200,let value else{throw Issue.network}
    return value
}
typealias Transport=(URLRequest) async throws ->JSON
struct WebCalendar {
    let clients:[String:String]
    let vault:Vault
    let request:Transport
    let browse:(URL,Callback) async throws ->String
    func token(_ provider:Provider,_ grant:[String:String]) async throws ->JSON {
        guard let client=clients[provider.rawValue],!client.isEmpty else{throw Issue.setup}
        var fields=grant
        fields["client_id"]=client
        if provider == .google,let secret=clients["googleDesktopSecret"],!secret.isEmpty{fields["client_secret"]=secret}
        var req=URLRequest(url:URL(string:provider.token)!)
        req.httpMethod="POST"
        req.setValue("application/x-www-form-urlencoded",forHTTPHeaderField:"Content-Type")
        req.httpBody=Data(encode(fields).utf8)
        return try await request(req)
    }
    func get(_ url:String,_ bearer:String) async throws ->JSON {
        guard let endpoint=URL(string:url) else{throw Issue.invalid}
        var req=URLRequest(url:endpoint)
        req.setValue("Bearer "+bearer,forHTTPHeaderField:"Authorization")
        return try await request(req)
    }
    func connect(_ provider:Provider,_ expected:String?) async throws ->Account {
        guard let client=clients[provider.rawValue],!client.isEmpty else{throw Issue.setup}
        let callback=try Callback(provider)
        let code=try await browse(callback.loginURL(provider,client),callback)
        let tokens=try await token(provider,["grant_type":"authorization_code","code":code,
                                            "redirect_uri":callback.redirect,"code_verifier":callback.verifier])
        guard let access=tokens["access_token"] as? String,!access.isEmpty,
              let refresh=tokens["refresh_token"] as? String,!refresh.isEmpty else{throw Issue.reconnect}
        let who=try await get(provider.profile,access)
        guard let subject=who[provider == .google ? "sub":"id"] as? String,!subject.isEmpty,
              let email=(who["email"] ?? who["mail"]) as? String ?? who["userPrincipalName"] as? String,!email.isEmpty else{throw Issue.invalid}
        let id=digest(provider.rawValue+"|"+subject)
        if let expected,expected != id {throw Issue.mismatch}
        return Account(id:id,provider:provider,client:client,email:email,refresh:refresh,access:access,
                       expires:Date().timeIntervalSince1970+((tokens["expires_in"] as? Double) ?? 3600))
    }
    func events(_ account:Account) async throws ->[JSON] {
        let now=Date(),iso=ISO8601DateFormatter()
        let start=iso.string(from:now),end=iso.string(from:now.addingTimeInterval(604800))
        let google=account.provider == .google
        let params=google ? ["timeMin":start,"timeMax":end,"singleEvents":"true","orderBy":"startTime",
                              "maxResults":"25","fields":"items(summary,start,status)"] :
            ["startDateTime":start,"endDateTime":end,"$select":"subject,start,isCancelled","$top":"25","$orderby":"start/dateTime"]
        let data=try await get(account.provider.events+"?"+encode(params),account.access)
        guard let rows=data[google ? "items":"value"] as? [JSON] else{throw Issue.network}
        let formatter=DateFormatter()
        formatter.dateStyle = .medium
        formatter.timeStyle = .short
        let day=DateFormatter()
        day.locale=Locale(identifier:"en_US_POSIX")
        day.dateFormat="yyyy-MM-dd"
        return rows.prefix(25).compactMap { row -> JSON? in
            guard row["status"] as? String != "cancelled",row["isCancelled"] as? Bool != true,
                  let when=row["start"] as? JSON else{return nil}
            var stamp=when["dateTime"] as? String ?? ""
            if !google {stamp=String(stamp.prefix(19))+"Z"} // Graph returns UTC without Prefer.
            stamp=stamp.replacingOccurrences(of:"\\.[0-9]+",with:"",options:.regularExpression)
            guard let date=iso.date(from:stamp) ?? day.date(from:when["date"] as? String ?? ""),date>=now,date<now.addingTimeInterval(604800) else{return nil}
            let title=(row[google ? "summary":"subject"] as? String ?? "").components(separatedBy:.newlines).joined(separator:" ")
            return ["name":String(title.prefix(180)),"start":formatter.string(from:date),
                    "time":Int64(date.timeIntervalSince1970*1000),"kind":"event","account":account.id]
        }
    }
    func run(_ action:String,provider:Provider?=nil,id:String?=nil) async throws ->JSON {
        var accounts=try vault.load()
        if action=="connect",let provider {
            let fresh=try await connect(provider,id)
            accounts.removeAll{$0.id==fresh.id}
            accounts.append(fresh)
            try vault.save(accounts)
        }else if action=="disconnect",let id {
            accounts.removeAll{$0.id==id}
            try vault.save(accounts)
        }else if action != "sync" && action != "list" {throw Issue.invalid}
        var rows=[JSON](),errors=[String:String]()
        if action != "list" {
            for i in accounts.indices {
                let a=accounts[i]
                do {
                    guard clients[a.provider.rawValue]==a.client else{throw Issue.setup}
                    var renew=a.expires<=Date().timeIntervalSince1970+120
                    if !renew {
                        do {rows+=try await events(a)}
                        catch Issue.reconnect {renew=true}
                    }
                    if renew {
                        let t=try await token(a.provider,["grant_type":"refresh_token","refresh_token":a.refresh])
                        guard let access=t["access_token"] as? String,!access.isEmpty else{throw Issue.reconnect}
                        accounts[i].access=access
                        if let next=t["refresh_token"] as? String,!next.isEmpty{accounts[i].refresh=next}
                        accounts[i].expires=Date().timeIntervalSince1970+((t["expires_in"] as? Double) ?? 3600)
                        try vault.save(accounts)
                        rows+=try await events(accounts[i])
                    }
                }catch{errors[a.id]=((error as? Issue) ?? .network).rawValue}
            }
        }
        return ["accounts":accounts.map{$0.display},"rows":rows,"errors":errors]
    }
}

#if !OAUTH_TEST
@main struct CalendarLogin {
    static func main() async {
        signal(SIGPIPE,SIG_IGN)
        var response:JSON
        do {
            guard let line=readLine() else{throw Issue.invalid}
            let data=Data(line.utf8)
            guard let input=try JSONSerialization.jsonObject(with:data) as? JSON,
                  let action=input["action"] as? String,let profile=input["profile"] as? String,!profile.isEmpty else{throw Issue.invalid}
            let file=URL(fileURLWithPath:CommandLine.arguments[0]).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Resources/calendar-clients.json")
            let clients=try JSONDecoder().decode([String:String].self,from:Data(contentsOf:file))
            let web=WebCalendar(clients:clients,vault:Keychain(profile:profile),request:fetch,browse:{ url,callback in
                let ok=await MainActor.run {NSWorkspace.shared.open(url)}
                guard ok else{throw Issue.browser}
                return try callback.wait(watchParent:true)
            })
            response=try await web.run(action,provider:(input["provider"] as? String).flatMap(Provider.init),id:input["id"] as? String)
        }catch{response=["error":((error as? Issue) ?? .network).rawValue]}
        if let data=try? JSONSerialization.data(withJSONObject:response){FileHandle.standardOutput.write(data)}
    }
}
#endif
