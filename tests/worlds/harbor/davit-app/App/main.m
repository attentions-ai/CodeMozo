#import <Foundation/Foundation.h>
#import "Deck.h"  // => import App/Deck.h

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        Deck *deck = [[Deck alloc] init];  // => ref App/Deck.h::Deck; call App/Deck.h::Deck
        [deck launch];  // => call App/Deck.m::Deck.launch
    }
    return 0;
}
