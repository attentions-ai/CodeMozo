-module(capstan).
-export([wind/1]).

wind(Turns) ->
    clamp(Turns) + rest(Turns) + bar:push(1).  % => call ::clamp; call ::rest; ??

clamp(T) when T < 0 -> 0;
clamp(T) -> T.

rest(N) -> N.
