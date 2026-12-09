{-# LANGUAGE MultilineStrings #-}
module MultilineComments where

-- GHC 9.12.1 crashes on the first string (GHC #25609)
x = """{- not a comment -}"""
y = """-- | not a comment"""
z = """-- not a comment"""
w = (1)
