-module(capstan).
-export([wind/1]).

wind(Turns) ->
    clamp(Turns) + rest(Turns) + rest(Turns, 2) + bar:push(1).  % => call ::clamp/1; call ::rest/1; call ::rest/2; call beam2/bar.erl::push/1

clamp(T) when T < 0 -> 0;
clamp(T) -> T.

rest(N) -> N.

rest(N, M) -> N + M.
