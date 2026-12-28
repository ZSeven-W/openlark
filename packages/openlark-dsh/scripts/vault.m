// One device grant for this macOS login. Never put credentials in arguments,
// preferences or logs. The probe namespace cannot access the real grant.
#import <Foundation/Foundation.h>
#import <Security/Security.h>

int main(int argc, const char *argv[]) {
  @autoreleasepool {
    if (argc != 3 || SecKeychainSetUserInteractionAllowed(false) != errSecSuccess) return 1;
    NSString *op = @(argv[1]), *slot = @(argv[2]);
    if (![slot isEqual:@"device"] && ![slot hasPrefix:@"test-"]) return 1;
    NSMutableDictionary *q = [@{
      (id)kSecClass:(id)kSecClassGenericPassword,
      (id)kSecAttrService:@"org.zseven.openlark.office.v1",
      (id)kSecAttrAccount:slot
    } mutableCopy];
    OSStatus status;
    if ([op isEqual:@"read"]) {
      q[(id)kSecReturnData] = @YES;
      CFTypeRef item = NULL;
      status = SecItemCopyMatching((CFDictionaryRef)q, &item);
      if (status == errSecItemNotFound) return 0;
      if (status == errSecSuccess && item) {
        [[NSFileHandle fileHandleWithStandardOutput] writeData:(NSData *)item];
        CFRelease(item);
      }
    } else {
      NSData *input = [[NSFileHandle fileHandleWithStandardInput] readDataToEndOfFile];
      if (!input.length || input.length > 4096) return 1;
      NSDictionary *v = [NSJSONSerialization JSONObjectWithData:input options:0 error:nil];
      if (![v isKindOfClass:[NSDictionary class]] || ![v[@"id"] isKindOfClass:[NSString class]]
          || ![[NSUUID alloc] initWithUUIDString:v[@"id"]]) return 1;
      // A delayed logout must never remove a newer device login.
      q[(id)kSecAttrLabel] = [@"OpenLark · " stringByAppendingString:v[@"id"]];
      if ([op isEqual:@"clear"]) {
        status = SecItemDelete((CFDictionaryRef)q);
        if (status == errSecItemNotFound) return 0;
      } else if ([op isEqual:@"add"]) {
        q[(id)kSecValueData] = input;
        status = SecItemAdd((CFDictionaryRef)q, NULL);
        if (status == errSecDuplicateItem) return 2;
      } else return 1;
    }
    return status == errSecSuccess ? 0 : 1;
  }
}
