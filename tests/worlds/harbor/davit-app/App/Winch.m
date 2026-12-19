@import Foundation;
@import DavitKit;  // => import davit-kit:DavitKit/DavitKit.h

void DVAWinchAll(NSArray<Davit *> *davits) {  // => ref davit-kit:DavitKit/Davit.h::Davit
    for (Davit *davit in davits) {  // => ref davit-kit:DavitKit/Davit.h::Davit
        [davit lower:DVTTurns(1, 2)];  // => call davit-kit:DavitKit/Davit.m::Davit.lower:; call davit-kit:DavitKit/Feet.m::DVTTurns
    }
}
