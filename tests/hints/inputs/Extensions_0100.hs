{-# LANGUAGE QuasiQuotes, TemplateHaskell #-} 
f x = x + [e| x + 1 |] + [foo| x + 1 |]
