{-# LANGUAGE QuasiQuotes, OverloadedStrings #-} 
main = putStrLn [f|{T.intercalate "blah" []}|]
