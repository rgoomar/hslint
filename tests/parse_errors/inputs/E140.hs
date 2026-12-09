{-# LANGUAGE TemplateHaskell #-}
module M where
$([d| f = 1
       where
       g :: Int
    |])
